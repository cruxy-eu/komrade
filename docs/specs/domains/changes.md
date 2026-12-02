# Changes, stacks and the inbox

Review knows the branches that my sessions and worktrees have checked out, and the pull requests that concern me.
The sessions tell it which checkouts there are, a forge tells it which pull requests there are, and git tells it what is in each of them.
It arranges them into stacks, and lists them in the inbox.

Everything reaches review as an event or a stream, and a forge is asked only when someone looks.
[Where review gets its data](../architecture/sources.md) has the decisions behind this document.

This document covers what review knows about many changes at once.
[Reviewing](reviewing.md) covers what it knows about the one I have open.

## Change

A change is the work on one branch of one repository, as my checkouts and its pull request show it.
Its identity is its [repository](fleet.md#repository) and its branch: `github.com/cruxy-eu/komrade`, `feature/review/104-control`.
Every operation and every message names it that way.

- **A change is a branch that a worktree of mine has checked out.**
  Review knows a change because the sessions stated a [checkout](#checkout) of its branch.
  A pull request alone makes no change: one with no worktree of mine is not in the inbox.
- **A change has a pull request, or none yet.**
  A [forge](#forges) tells of the open pull requests that concern me, and each is attached to the change of its repository and its head branch.
  A session that pushed nothing is a change without one.
- **A draft is attached like any other.**
  An agent opens a draft when it starts and pushes as it goes, so its row shows its pull request and its checks from its first push.
  That is a convention of the agent, and review only shows the draft.
- **A forge says which commits a change holds, and git says what is in them.**
  A forge never hands over a diff.
- **What a forge said is kept.**
  Review keeps the last answer of every forge in the [workspace](reviewing.md#the-workspace).
  When the forge cannot be asked, the change keeps what was last known, and the inbox says how old that is.
- **What is not pushed is not seen.**
  An uncommitted edit and a commit that stayed on a machine are in no pull request, and review reads no worktree for them.

### Checkout

A checkout is a worktree of mine that has a branch of a repository checked out.
The sessions state the checkouts, and they are what the session picker lists: the worktrees of my projects and of my sessions.

| Field | Meaning | Example |
|---|---|---|
| `worktree` | Its path, which names it. | `/Users/tom/git/cruxy/komrade/review-github` |
| `repository` | The repository that the remote of its clone names. | `github.com/cruxy-eu/komrade` |
| `branch` | The branch it has checked out. | `feature/review/github-pull-requests` |
| `project` | What it is called in its project, when it is in one. A label. | `cruxy/komrade/review-github` |
| `sessions` | The sessions that live in it. Labels. | |
| `started_from` | The branch a session of it was started from, when one is known. | `main` |

- **The sessions state the whole set, as one event**, with the moment it is as of: `CheckoutsChanged`.
  The daemon states it when the data of its overview changed, and once when it starts.
  Nothing is searched for it, and nothing runs by the clock for it.
- **Taking it is idempotent.**
  Review holds one set and its moment.
  The same set twice changes nothing, and a set that is older than the one held is left out.
- **A worktree without a branch is no checkout**, and neither is one of a clone whose remote names no repository.
- **Several worktrees on one branch are one change**, which holds each of them.
- **Review reads nothing of a checkout.**
  It knows no commit of it and no diff: what git knows of a worktree is not review's.

### Pull request

A pull request is what a forge knows about a change.
Review holds a **summary** of every open pull request that concerns me:

| Field | Meaning | Example |
|---|---|---|
| `repository` | The repository it is in. | `github.com/cruxy-eu/komrade` |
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
| `concern` | Why it concerns me: I opened it, or it asks for my review. Empty when a feed brings it without it concerning me. | Opened by me |
| `fetch` | Where git finds it: the address of its repository, and the ref its forge keeps its head under. | `refs/pull/104/head` |

- **A pull request concerns me** when I opened it, or when it asks for my review.
  My agents push under my login, so their pull requests are mine.
- **The forge says which pull requests concern me.**
  Review names no repository to it, and keeps no list of repositories.
  GitHub's feed brings no pull request of someone else that asks nothing of me.
  So a worktree of mine on such a branch is a row without a pull request.
- **A pull request belongs to the change of its head branch.**
  When two open pull requests come from one branch, into two bases, the one with the lowest number is the change's.
- **Review holds open pull requests only.**
  A pull request that is merged or closed leaves with the next delivery of its forge.
  Its change stays for as long as a worktree of mine has its branch.
- **A summary is cheap.**
  It is what a row of the inbox needs.
  The description, the checks one by one and the timeline are [content](reviewing.md#content), read for the pull request I have open.

### Where a diff comes from

A diff comes from git, always, in a clone that review keeps itself.

| The head of the change | Its diff | Without the internet |
|---|---|---|
| Was fetched | Git reads it in [review's own clone](#reviews-own-clone), between the merge base of the base branch and the head commit. | It works. |
| Was not fetched yet | Review fetches it when I open the change, and before that for the unread changes it [fetches ahead](reviewing.md#content). | It says that its commits are not on the machine. |

A diff is text in the unified format, and nothing after this table knows where its commits came from.

### Review's own clone

Review keeps a bare clone of each repository that has a change I looked at, in komrade's data directory.

- **Review alone writes it**, and review writes into no clone of mine.
  It finds no clone of mine either: nothing scans for one.
- **A head is fetched once.**
  The summary of a pull request says where git finds it: `refs/pull/104/head` on GitHub, and the same on a Forgejo.
  Review fetches that ref and the base branch, and keeps each head it fetched under a ref of the clone, so an older head stays readable.
- **A fetch happens when someone looks.**
  It happens when a review screen opens on a head the clone does not have, when that head moves while the screen is open, and ahead of time for a bounded number of unread changes.
- **A pull request from a fork is fetched the same way**: its forge keeps its head in the repository it merges into.
- **Every head that was fetched has its diff without the internet**, and what is new since my last look.

Review reaches its clones through a contract, `Clones`, and `komrade_review_git` fills it through `komrade-git`.

## Stack

A change is **stacked on** another one when its base is the branch of that one, in the same repository.
A **stack** is a tree of changes that are stacked on each other.

```mermaid
flowchart BT
  A["104-control<br/>base: main · #104"]
  B["105-review<br/>base: 104-control · #105"] --> A
  C["107-feed<br/>base: 105-review · #107"] --> B
  D["109-diff<br/>base: 105-review · #109, a draft"] --> B
```

- **A base is the base of the pull request**, and the branch a session of the change was started from when it has no pull request.
  Without either, the base of a change is not known.
- **Nothing is stacked on a change whose base is not known.**
  The worktree of `main` is such a change: every branch of a repository would hang under it otherwise.
- **A stack holds changes alone.**
  A pull request in the middle of a stack that no worktree of mine has checked out is no change, so the one above it is a root, and names its base.
- **The root of a stack is compared with a branch that no change is stacked on.**
  That is the default branch, most of the time.
- **A change has one parent at most**, because it has one base.
- **A pull request from a fork is no parent.**
  Its head branch is in another repository, so no base in this one names it.
  Until [forks](../open-questions.md#pull-requests-from-forks) are decided, it is attached to no change either, also when its branch has the name of mine.
- **A stack is a tree, not a list.**
  Two changes can be stacked on the same one.
  The children of a change are listed by the number of their pull request, and the ones without one after them, by branch.
- **A cycle is cut.**
  Two changes whose bases name each other would never reach a root.
  The one whose branch sorts first becomes the root.
- **A stack follows what happens.**
  When the change at the root merges, its forge points its children at the branch below, and each child becomes the root of its own stack with the next delivery of the forge.
  When its worktree is removed, the change leaves, and its children become roots.

A change has a **position** in its stack: `2/4` is the second of four, counted from the root down, each change before its children.
The strip above the code shows it.

## Inbox

The inbox is the changes of my checkouts: a row for each branch that a session or a worktree of mine has checked out.

- **A row exists because a worktree of mine has its branch.**
  That is the one reason, so a row names none.
- **A pull request is on the row of its repository and its head branch.**
  Its summary says how it concerns me: I opened it, or it asks for my review.
- **A pull request that has no row is not in the inbox.**
- **Showing only the rows that have a pull request is a filter of the app**, and no part of the data.

Review's [events](../architecture/events.md) `ChangeAppeared`, `ChangeMoved`, `PullRequestChanged` and `ChangeLeft` are about the changes of the inbox.

The inbox lists stacks, not single changes.
Each stack appears as one tree, with every change at its place.

```text
cruxy/komrade · 6
  ● #104 feat(control): operations, errors and live stream     ✓
  ●   └ #105 feat(review): changes, stacks and the feed         ✓
  ●       ├ #107 feat(review): pull requests from GitHub        ●
          ├ #108 feat(daemon): mount the review feature         ✕
  ●       └ #109 draft · show the diff of a pull request        ●
    #101 fix(picker): keep the selection when a row disappears  ✓
```

| A row shows | From |
|---|---|
| Its branch, its worktrees and the sessions in them | The sessions. |
| The number and the title of its pull request, and that it is a draft, when it has one | The forge. |
| Its checks | The forge. |
| My last verdict, once [reviews](reviewing.md#reviews) exist | komrade. |

When each source last said something, or that a forge cannot be reached, is on [the inbox](#the-sources-of-the-inbox), and on no row.

### Groups

The inbox has one group for each repository that has a change in it.
A group is shown under the name of the [project](fleet.md#project) that names the repository in the configuration, and under `owner/name` otherwise.
The aliases of that project find the group in a search, as they do in the session picker.

The order of the groups, and the changes I opened last on top, are a matter of [the app](hq.md#the-inbox-list).
Review lists the groups by repository, and the stacks of a group by the number of their root's pull request, the ones without one after them, by branch.
A group only groups: it says nothing of a source.

### What an entry holds

| Part | Meaning |
|---|---|
| The change | Its repository and its branch. |
| The base | The branch it is compared with, when it is known. |
| The checkouts | Every [worktree](#checkout) that has its branch, with its sessions. There is one at least. |
| The pull request | Its [summary](#pull-request), when it has one. |
| Unread | Whether it [moved on since I read it](reviewing.md#read-mark), and how many commits it gained. |
| The children | The entries that are stacked on it. |

### The sources of the inbox

The inbox lists where its data comes from, and how current each source is, so an empty inbox says why it is empty.

| Source | Says |
|---|---|
| The sessions | My checkouts, which make the rows. |
| Each forge, by its host | The pull requests that concern me there, which are attached to the rows. |

Each source has a **status**:

| Status | Meaning |
|---|---|
| Waiting | The source has said nothing in this run. |
| Current | What it said last is as of a moment: `GitHub · as of 14:02`. |
| Old | A forge cannot be reached, or refuses. The status says why, and since the first failure after the last answer, and the rows keep what was last known. |

- **The sessions are current as of the moment their checkouts were stated for.**
  That is as current as the overview of the daemon, which rests while nothing reads it.
- **A forge that never answered still says why**: `GitHub · not signed in` stands over an inbox whose rows have no pull request.

A repository has a group for as long as it has a change in the inbox.
Nothing else is kept of it.

## Forges

A [forge](fleet.md#forge) is where a repository's pull requests live.
Review is built from what forges know, and it never writes a review to one.

Review speaks to a forge through two contracts, and knows nothing of what is behind them:

| Contract | Review asks a forge |
|---|---|
| `PullRequestFeed` | For the open pull requests that concern me there. See [the feed](#the-feed). |
| `PullRequestContent` | For the forge's part of the [content](reviewing.md#content) of one pull request: its description, its checks and its timeline. Never for a diff. |

- **One adapter serves one kind of forge**, and fills both contracts for it.
  GitHub has one now, and Forgejo gets one later.
- **Review routes by host.**
  The content of a pull request is asked at the forge its repository names, and review itself never knows which kind that is.
- **Review's own words are the same for every forge.**
  A pull request and the state of a check mean the same wherever they come from.
  An adapter translates what its forge says into them.
- **Review writes no review to a forge.**
  What I say about a change is [komrade's own](reviewing.md#reviews), and stays there.
- **Merging is the one thing review asks a forge to do**, and only because the forge is where a pull request merges.
  It is a third contract, `PullRequestMerge`, that an adapter may leave out.
  It comes [late](../plan.md#18-merging-through-a-forge), and nothing else needs it.
- **With no forge, the rows have no pull request.**
  A forge that cannot be reached leaves what it last said, and every diff that was fetched.

| Forge | Reached through | Its feed |
|---|---|---|
| GitHub | The crate `komrade-github`, and nothing else. | It is asked, when I look: GitHub cannot tell komrade anything. |
| Forgejo | Its own adapter, over Forgejo's API. Later. | It tells: its webhooks reach the daemon on the home network. |

## The feed

The feed is how pull requests reach review.
It is a contract of review, `PullRequestFeed`, and each forge's adapter fills it for its forge.

A feed is a stream: review follows it, and never asks it for a value.

- **The forge says what concerns me.**
  Review hands a feed no repositories.
  The feed brings the open pull requests that I opened and the ones that ask for my review, wherever on its forge they are.
- **Review says when someone looks.**
  A feed works while someone [follows the live stream](../architecture/control-plane.md#followers) of the inbox, and rests while nobody does.
  A feed that comes out of a rest brings itself up to date at once.
- **Review says which pull requests are open on a review screen.**
  A feed brings each of them up to date when someone starts to [follow that change](../architecture/control-plane.md#the-live-state-of-a-change), and keeps it as current as its forge allows after that.
- **A delivery is the whole of one forge.**
  It holds the summary of every open pull request that concerns me there, as the forge has them at that moment.
  Review replaces what it held, attaches each pull request to its row, builds the stacks again and tells its followers what changed.
  It also keeps the delivery in the workspace, so the next run starts from it.
- **A feed holds its set, and hands it over whole.**
  A delivery that arrives twice, late or out of order changes nothing wrong.
- **A failure has a reason.**
  Review decides on three of them: I am not signed in to the forge, the forge asks to wait, or the forge cannot be reached.
  Each one leaves what was known in place, and makes the status of the forge *old*, in [the sources of the inbox](#the-sources-of-the-inbox).
- **Review can ask a forge now.**
  It does so when I ask for a refresh, and when the window of the app comes to the front.
- **How a feed knows is its adapter's own matter.**
  One is told by its forge, and one has to ask.
  Either way it hands over the whole of its forge, and review cannot tell the two apart.

### GitHub's feed

GitHub can tell only through webhooks, and komrade uses none.
So GitHub's adapter asks, when something says that I look, and never by the clock.

It asks through `komrade-github`, with the login that crate has, and with one GraphQL query.

| Event | It asks |
|---|---|
| The inbox gets its first follower: HQ opens | Which open pull requests I opened, and which ask for my review. |
| The window of HQ comes to the front | The same. The app sends `refresh` for it. |
| A change gets its first follower: its review screen opens | That pull request, and the checks of its head. |
| I press refresh | Everything above, for what is followed. |

Asking for the pull requests that concern me is one **round**, and a round ends with one delivery of the whole set.
A round is one query, which asks for two lists, and for each pull request on them whole:

| List | Holds |
|---|---|
| Mine | The open pull requests I opened, drafts among them. |
| Asked | The open pull requests that ask for my review by my name, and not through a team I am in. |

- **A pull request arrives whole**: everything its [summary](#pull-request) holds, with how its checks stand, its check runs and its statuses counted together.
- **A pull request that is on both lists is mine.**
- **A list longer than 100 is read page after page**, one query for each page, up to `review.pull_request_limit`.
  What I opened is read first.
- **A round reads everything again.**
  The feed holds nothing between two rounds: a pull request that left both lists, or that is not open any more, is not in the next delivery.
- **An event while a round runs starts no second round**, and a feed that is told to rest gives its round up.
- **Why not REST with conditional requests**: GitHub tags no answer of its search with an `ETag`, so the lists would be read each time anyway, and each pull request and its checks would be a request of their own.
  [Where review gets its data](../architecture/sources.md#what-github-answers) has what was found.

```mermaid
sequenceDiagram
  participant Q as HQ
  participant R as Review
  participant A as GitHub's adapter
  participant G as GitHub

  Q->>R: follows the inbox
  R->>A: work
  A->>G: one query: what I opened, and what asks for my review?
  G-->>A: both lists, each pull request whole
  A->>R: Delivered, the whole set
  Note over Q,G: Nothing is asked while nothing happens.<br/>The inbox says: GitHub · as of 14:02
  Q->>R: refresh: the window came to the front
  R->>A: ask now
  A->>G: the same query
  G-->>A: both lists: pull request 104 has a new head
  A->>R: Delivered, the whole set
  Q->>R: follows the change of pull request 104
  R->>A: look at pull request 104
  A->>G: pull request 104, and its checks?
  G-->>A: pull request 104, as it is now
  Q->>R: closes its window
  R->>A: rest
```

- **What GitHub said is as of the last event**, and the inbox says when: `GitHub · as of 14:02`.
- **It goes stale while a screen stays open and I do nothing.**
  A push and a check that finishes show when I come back to the window, or press refresh.
  That is the price of no timer where a forge cannot tell.
- **The adapter obeys what GitHub says about waiting**: a `Retry-After`, a rate limit that ran out.
  Review hears that the forge asks to wait, and until when, and the next event after that asks again.
  An event before that moment asks nothing, and says again that the forge asks to wait.
- **It needs the login of `gh`.**
  Without one, review hears that I am not signed in, and the next event tries again.
- **Nothing is asked while no app is open.**

| Setting | Meaning | Default |
|---|---|---|
| `review.pull_request_limit` | The most open pull requests read of one forge: the ones I opened first, the one that changed last first. | 200 |

Two things can replace this adapter later, behind the same contract, and nothing in review would change: one that asks at an interval while someone looks, and a bot that listens to GitHub's webhooks.

### Forgejo's feed

A Forgejo on the home network reaches the daemon, so it tells.
Its adapter comes [later](../plan.md#20-forgejo).

- **The daemon takes its webhooks** on a listener that the home network reaches, checks the signature of each, and hands it to the adapter.
- **The adapter asks once when it starts to work**, and applies each delivery to the set it holds after that.
- **It asks once more when I ask for a refresh, and each time it starts to work.**
  That heals a delivery that was lost while the laptop slept or was elsewhere.
- **It never asks at an interval.**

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
| **Entities** | None. |
| **Value objects** | `Repository`, `BranchName`, `CommitId`, each `Checkout` with its `ProjectLabel` and its sessions, `PullRequestSummary` with its `PullRequestNumber`, its `Checks`, how it concerns me and where git fetches it, `Position`. |
| **Store** | None. A change is live state: review builds it from what the sessions state and from what forges say. |

Invariants:

- A change has a checkout at least.
  One without does not exist.
- Every checkout of a change names its repository and its branch.
- The base of a change, when it is known, is another branch than its own.
- The pull request of a change has the change's branch as its head, in the change's repository.
- A change has one parent at most, and no change is its own ancestor.

The stack and the inbox are no aggregates.
They are worked out from the changes of a repository, and nothing keeps or names them.

### Stated checkouts

What the sessions last stated.

| | |
|---|---|
| **Root** | `StatedCheckouts` |
| **Identifier** | None: there is one, of the daemon's machine. |
| **Entities** | None. |
| **Value objects** | Each `Checkout`, and the moment the set is as of. |
| **Store** | None. The sessions state it again when the daemon starts. |

Invariants:

- It holds one set, whole: a newer set replaces everything it held.
- A set that is older than the one held changes nothing.

### Known pull requests

What a forge last said about the pull requests that concern me.

| | |
|---|---|
| **Root** | `KnownPullRequests` |
| **Identifier** | A `ForgeHost`: the host of the forge, in lowercase. |
| **Entities** | None. |
| **Value objects** | `PullRequestSummary` for every open pull request, the instant of the delivery, and how the last question ended. |
| **Store** | `ForgeMemory`: load every root, save one root, drop one root. |

Invariants:

- It holds one delivery, whole: a delivery replaces everything it held.
- A pull request number is there once for each repository.
- Every summary is of a repository of this forge.

### Known content

What a forge last said about one pull request, in full.

| | |
|---|---|
| **Root** | `KnownContent` |
| **Identifier** | The `Repository` and the `PullRequestNumber`. |
| **Entities** | None. |
| **Value objects** | The description, each check, the timeline, the head commit it was read at, and the instant it was read. |
| **Store** | `ContentMemory`: load one root, save one root, drop one root. |

Invariants:

- It belongs to one head commit: content of a newer head replaces it whole.
- It holds no commit and no patch: both are git's.

## Decided and open

Decided:

- A row of the inbox is a session or a worktree of mine: a branch that one has checked out.
  The pull requests that concern me, the ones I opened and the ones that ask for my review, are attached to their rows, and one without a row is not listed.
- Things get into the inbox by events that state the whole of what their source knows, so each can be taken twice, and nothing is loaded ad hoc.
- The inbox lists its sources, each with how current it is, and a group of a repository only groups.
- An agent is followed through its session, and the draft pull request it opens when it starts.
- Everything reaches review as a stream, and work happens only while someone looks.
- No webhook of GitHub is used, so GitHub is asked.
- Nothing in review runs by the clock.
- A Forgejo at home tells, through its webhooks.
- A diff comes from git, in a clone that review keeps, and works without the internet once its head was fetched.
- What a forge last said is kept, and shown as old when the forge cannot be asked.
- Review is generic over forges: GitHub now, Forgejo later, and a repository's forge follows from its remote.
- A stack is built from the bases of pull requests, and from the branch a session was started from where there is none, at any depth.
- What git knows of a worktree, its commits and its uncommitted changes, is not read: diffs come later, from review's own clones.

Open, and written here as its recommendation says:

- [When GitHub is asked.](../open-questions.md#when-github-is-asked)
  This document asks on events, and lets what GitHub said go stale in between.
- [Whether review keeps its own clones.](../open-questions.md#reviews-own-clones)
  This document keeps one for each repository.
- [Which pull requests ask for my review.](../open-questions.md#which-pull-requests-ask-for-my-review)
  This document takes the ones that name me.
- [Whether review fetches ahead.](../open-questions.md#fetching-ahead)
  This document does, for the unread changes.
- [Whether the changes below mine are listed.](../open-questions.md#the-changes-below-mine)
  This document lists a change only where a worktree of mine has its branch.

Open:

- [Pull requests from forks.](../open-questions.md#pull-requests-from-forks)
