# Where review gets its data

Review shows, for each workspace of mine, its pull requests and the stacks they are in, and what each one changes.
This document says where it learns that from: what makes a row of the inbox, how a pull request reaches komrade, what runs while I look and what does not, and where a diff is read.

Tom decided the frame, and this document designs inside it.
The other specs are written as it says; where one still says otherwise, this document holds.

Tom revised three things in it on 2026-12-07, on [the page on changes and items](../changes-and-items.html), and there the other specs hold:

- **Review knows changes, and no rows.**
  A source of rows is a contract of the inbox, which is a crate of its own, and the feature `workspaces` fills it; review hears the branches of what a source states: see [the inbox](../domains/changes.md#inbox).
- **A pull request with no worktree of mine has an item**, in a group that holds a checkout of its repository, or in one named after its repository: see [a change with no checkout](../domains/changes.md#a-change-with-no-checkout).
- **A branch with no pull request can be unread**, and a pull request does not take over: a change has a local head and a pushed head, and the feature `workspaces` states the head commit of each branch: see [heads](../domains/changes.md#heads).

The sections below are as they were written, and name what they are revised by where it matters.
[The data-flow page](../review-data-flow.html) draws the flows of this document: the parts, each moment as a sequence, and the choices in them.
Tom approved it on 2026-12-04, so those choices are decided as this document recommended them.
[Questions for Tom](#questions-for-tom) lists his answers, and what is left for him.

## What Tom decided

| Decision | Means here |
|---|---|
| **The inbox is generic, and a source maps its data into it.** | The inbox is groups of rows, and the sources with their status. A row has a name, a title, badges, rows under it, and whatever is attached to it: a session, a worktree, a branch, a pull request. A row needs nothing attached. Tom: "The inbox screen should be able to be built without actual data, so the source maps it to inbox things." |
| **It shows what the session picker shows, under projects.** | A project, then its workspaces with their sessions, each with its pull request when it has one, then under each its stack. That is what the features `workspaces` and `sessions` state. Nothing new scans, watches a file system or installs a git hook: the machines know these workspaces already. |
| **A pull request is attached, and makes no item by itself.** | The pull requests of GitHub and of a Forgejo come through a feed. Each is attached to the rows that name its repository and its head branch, and appears in the stack under them. Showing only the rows that have a pull request is a filter of the app, later. Since 2026-12-07 one with no worktree of mine that is in no stack of a row has [an item of its own](../domains/changes.md#a-change-with-no-checkout). |
| **Things get into the inbox as a stream of events, and nothing is loaded ad hoc.** | A source is followed: each time it has something to say, it states the whole of what it has, with the moment that is as of. Taking a set twice changes nothing, and an older one that arrives after a newer one is left out. What makes a source speak can change later, and review and the inbox do not. |
| **The inbox says where it has its data from.** | It lists its sources, each with how current it is: `Workspaces · as of 14:02`, `GitHub · not signed in`. An empty inbox says why. |
| **An agent is followed through its session, and its draft pull request.** | Its session is a row from the start. An agent opens a draft as soon as it starts, and pushes as it goes, so the row has its pull request and its checks. That is a convention for the agent. |
| **Inside komrade everything is a stream.** | A feed hands review what changed, and the control plane streams it to HQ. Nothing inside komrade asks again and again. |
| **No GitHub webhooks.** | GitHub cannot tell komrade anything, so GitHub is asked. This document says plainly when, and what goes stale in between. |
| **GitHub is asked with one GraphQL query.** | One query answers which pull requests concern me, each whole. Its REST API would need a search for each list, which it answers with no `ETag`, and then requests for each pull request and its checks: see [what GitHub answers](#what-github-answers). |
| **A Forgejo at home may push.** | Its webhooks reach the daemon on the home network. It is the push case of the same contract. |
| **Work only while someone looks.** | A forge is asked about the inbox while the inbox is followed, and about one pull request while its review screen is open. Otherwise nothing runs. |
| **Diffs work without the internet.** | The commits of a pull request are fetched into a clone on the machine, once, and read there. |
| **Review keeps its own clones, and fetches ahead.** | One bare clone for each repository, in komrade's data directory, and nothing is written into a clone of mine. The heads of a few unread changes are fetched before I select them. |
| **A branch with no pull request shows its diff.** | From the commits that the clone on this machine has, fetched into review's clone when I look. Review reads commits, and never a working tree. |
| **HQ says what it looks at by following a stream.** | The app follows the live stream of the change that the selected row names, and its content arrives there. No operation says that a review opened or closed. |
| **GitHub is asked on events alone.** | When HQ opens, when its window comes to the front, when a change gets its first follower and when I refresh. No timer, and the inbox says as of when. |
| **The session picker stays as it is, and the fleet is set aside.** | `komrade-session-picker`, the overview, the workspace of `komrade_machine` and the cache of `komrade_github` are not changed. The workspace and the session registry are read, as the overview reads them. One machine. Phase A of [the plan](../plan.md) rebuilds them on the model of workspaces. |

## The design in short

| Question | Answer |
|---|---|
| [What the inbox is built from](#1-the-inbox-is-generic) | Rows that sources state. The feature `workspaces` states my workspaces, under their projects. The open pull requests that concern me are attached to the rows that name their branch. |
| [How pull requests arrive](#2-how-pull-requests-arrive) | Through one contract, the feed, which is a stream. GitHub's adapter fills it by asking GitHub when something says that I look, and at no other moment: no timer. Forgejo's adapter fills it from webhooks. Review cannot tell the two apart. |
| [What runs when](#3-work-only-while-someone-looks) | Nothing while HQ is closed. The list of pull requests for the inbox, and the whole of one pull request for its review screen, which HQ says is open by following a stream of that change. |
| [Where a diff comes from](#4-where-a-diff-comes-from) | Git, in a clone that review keeps itself: it fetches `pull/N/head` once for each new head, and every diff after that needs no network. |
| [What changes in what is merged](#5-what-changes-in-what-is-merged) | Reading the git state of a worktree goes, and so do the checkouts inside review. The inbox becomes generic, a source of rows is a contract next to the feed, and the control plane gains a stream for one subject. |
| [The plan](#6-the-plan) | [The plan](../plan.md) has phases A to F and the review track next to them. The steps of review keep their numbers. |

```mermaid
flowchart LR
  GH(["GitHub<br/>cannot push"])
  FJ(["Forgejo, at home<br/>pushes"])

  subgraph daemon["komrade daemon"]
    OV["The workspaces, a source of rows<br/>the feature workspaces<br/>through the routing of komrade_daemon"]
    AG["GitHub's adapter<br/>komrade_review_github<br/>asks when I look"]
    AF["Forgejo's adapter, later<br/>komrade_review_forgejo<br/>takes webhooks"]
    CL["Review's clones<br/>komrade_review_git<br/>one bare clone for each repository"]
    RV["Review<br/>the state machine"]
    CP["Control plane"]
  end

  subgraph hq["HQ"]
    INBOX["Inbox<br/>follows the inbox"]
    SCREEN["Review screen<br/>follows one change"]
  end

  OV ==>|"RowsStated: its rows, whole"| RV
  AG -.->|"one query, on each named event"| GH
  FJ ==>|"webhook, over the home network"| AF
  AG ==>|"Delivered: my pull requests"| RV
  AF ==>|"Delivered"| RV
  CL -.->|"git fetch pull/N/head, once for each new head"| GH
  CL -.-> FJ
  CL ==>|"commits and diffs"| RV
  RV ==>|"the inbox, and each open change"| CP
  CP ==>|"inbox stream"| INBOX
  CP ==>|"change stream"| SCREEN
  SCREEN -->|"following it says: this review is open"| CP
  INBOX -->|"following it says: someone looks"| CP
```

A thick arrow is a stream: the left side tells the right side.
A dotted arrow is a question that komrade asks, and what triggers it is named on it.

```text
 the workspaces, a source of rows ══ RowsStated, when a workspace or a session changed ═══════════════════▶ Review
 (the feature workspaces, routed by komrade_daemon)                                                  makes the rows
 GitHub ◀┄┄ one query, on each named event: no timer ┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄ GitHub's adapter ══ Delivered ══╗
 (cannot push)                                                                 (komrade_review_github)        ║
 Forgejo ══ webhook, over the home network ══▶ Forgejo's adapter, later ══ Delivered ═════════════════════════╣
 (pushes)                                      (komrade_review_forgejo)                                       ▼
 the forge's git ◀┄┄ git fetch pull/N/head, once for each new head ┄┄ Review's clones ══ commits · diffs ══▶ Review
                                                                      (komrade_review_git)                    ║
                                                                                                              ▼
                     HQ: inbox         ◀══ inbox stream ═══════════════════════════════════════════════ Control plane
                     HQ: review screen ◀══ change stream, one for each open review ═════════════════════════╝
                         following a stream is how HQ says that it looks

 ══▶ a stream: the left side tells      ┄┄▶ a question komrade asks
```

## 1. The inbox is generic

The inbox is what the screen is built from, and it knows nothing of where a row comes from.

| Part | Is |
|---|---|
| A **source** | A name that stays, a title, and a status: `Workspaces · as of 14:02`. |
| A **group** | A name that stays, a title, and its rows. A group is a project. |
| A **row** | A name that stays, a title, badges, what is attached to it, and the rows under it. |
| An **attachment** | Something a row is about: a workspace, a session, a worktree, a branch, a pull request, the position of its branch in its stack. The set is open. |

- **A row needs a name and a title, and nothing else.**
  Every attachment is optional, so a source can state a row for anything.
- **A source maps its own data into rows.**
  The inbox has no word for a project, for a workspace or for GitHub.
- **The inbox can be filled without real data.**
  `komrade-dev` states seeded rows, some with nothing attached, and the whole inbox is built from them.
- **A change stays what review works on.**
  A branch of a repository is what a pull request, a diff, a mark and a review hang off.
  A row reaches all of that by having a branch attached.

### A source of rows is a stream

A source of rows is a contract of review, `RowSource`, next to the feed of a forge.
Review follows it, and never asks it for a value.

| The source says | Meaning |
|---|---|
| Its rows, stated. | Every row it has to show, as they were at one moment. Review replaces what it held of that source. |

- **It is idempotent.**
  Review holds one set for each source, with its moment.
  The same set twice leaves everything as it is, and a set that is older than the one held is left out.
  The inbox is worked out from what review holds, so nothing is made twice.
- **A row has a name that its source chose**, and so has a group.
  The app keys and compares by them, and never by a title.
- **What makes a source speak is its own matter.**
  The workspaces speak when a workspace changed, and the sessions when a session did.
  Review and the inbox do not know what made them speak.

### The workspaces are the source of rows

A row of the inbox is a [workspace](../domains/workspaces.md#workspace).
The feature `workspaces` states them, and the routing of `komrade_daemon` hands what it states to review, which follows it through its contract, `RowSource`.
The feature [`sessions`](../domains/sessions.md) states the sessions of each machine the same way, and the inbox lists them under their workspace.
The daemon's own reporter, `CheckoutReporter`, which stated the worktrees and sessions of its overview, goes.

| What the feature knows | Becomes |
|---|---|
| A [project](../domains/workspaces.md#project) | A group, with the project's name. The per-machine `[projects.<name>]` of the configuration is gone. |
| A workspace | A row, called by its name in its project, with the workspace attached. |
| Its sessions | Listed under its row, as the feature `sessions` states them, with their status; the inbox works out the roll-up. One row for a workspace, however many sessions it has, and also with none. |
| The branches of its stack, in each repository it touches | Attached, with their repository and their base, and which one is checked out. Each is a change. |
| Its parent workspace | Its row is listed under that one's: it was stacked on it, or dispatched from it. |

- **It searches nothing.**
  The hub of a factory knows its workspaces, and each machine knows what runs on it.
  They speak when a workspace or a session changes, and once when the rows are first followed.
  No new scan and no new timer.
- **A repository is named by its remote.**
  A worktree of a clone whose `origin` names no repository attaches no branch.
- **It is as current as what the hubs last said.**
  A project whose hub does not answer keeps its rows as they last were, and the inbox says `Workspaces · as of 14:02`.

### What review hangs on a row

Review joins on one thing: the branch that is attached to a row.

- **A row that names a branch gets the pull request of that branch**, when a forge delivered one.
- **A row of a group that names a branch gets its stack under it**: the branches below it, the nearest first, and the ones stacked on it, each under the one it is stacked on.
  They come from the bases of the pull requests, and from the base a source states where there is no pull request.
  A pull request with no worktree of mine is listed there.
  As decided then it made no row of a group; since 2026-12-07 one that is in no such stack has [an item of its own](../domains/changes.md#a-change-with-no-checkout).
- **A row that is stated under an item, at any depth, and names a branch of its stack, is the row of that branch.**
  So a child workspace is under the branch it is stacked on, in the stack of its parent.
  The inbox works out its title where it ends up: under a row from another folder it starts with its own.
- **Nothing is stacked on a branch whose base nobody knows.**
  `main` is one, and every branch of a repository would hang under it otherwise.
- **A row with no branch passes through as it was stated.**

### The sources of the inbox

| Source | Says | Its status |
|---|---|---|
| A source of rows, as the workspaces | Its rows. | Waiting until it stated once, and then `as of 14:02`. It says next to it whether it looked everywhere yet. |
| Each forge, by host | The pull requests that concern me there. | Waiting until it answered, `as of 14:02`, or old since a moment, with the reason: I am not signed in, the program that signs in is not there, the forge asks to wait, or it cannot be reached. |

- **An empty inbox says why**: no source stated a row yet, or there is none, and whether GitHub answered.
- **A group only groups.**
  It carries no status.

### Following an agent

The workspace of an agent has a row from the moment it exists, and its session is listed under it.
An agent that opens a draft pull request when it starts, and pushes as it goes, has that pull request on its row from its first push.
Each push moves its row, and its diff is the one of what it pushed.

komrade needs nothing new for it: a draft is an open pull request, and the feed brings it.
The convention is the agent's, written where the agent reads its instructions, such as the `AGENTS.md` of a repository:

- Make a first commit, push the branch, and open a draft pull request at once.
  A forge refuses a pull request whose branch has no commit of its own, so the first commit comes first.
- Commit and push after each step of the work.
- Mark the pull request as ready when the work is done.

What this gives up, plainly:

- An edit that is not committed is not seen: nothing reads a working tree.
- A commit that stayed on the machine is not seen once its branch has a pull request: the change then shows what was pushed.
  A branch with [no pull request](#a-branch-with-no-pull-request) shows the commits that its clone has.
- An agent that does not follow the convention has a row with no pull request until it opens one.
- Every push of a draft may start the checks of the repository, where they run on drafts.

## 2. How pull requests arrive

### The feed is a stream

The feed is a contract of review, `PullRequestFeed`, and the adapter of each forge fills it.
Review never asks it for a value: it follows it.

| Review says | The feed does |
|---|---|
| Work, or rest. | It works while someone follows the inbox, and does nothing while nobody does. |
| These pull requests are open on a review screen. | It keeps each of them as current as its forge allows, for as long as it is in that set. |
| Ask now. | It brings itself up to date at once: I pressed refresh. |

| The feed says | Meaning |
|---|---|
| A delivery. | Every open pull request that concerns me on its forge, as the forge has them now. Review replaces what it held, and attaches each to the rows that name its repository and branch. |
| A failure. | I am not signed in, the program that signs in is not there, the forge asks to wait, or it cannot be reached. What was known stays. |

- **A delivery is the whole of one forge**, so one that arrives twice, late or out of order changes nothing wrong.
- **How a feed knows is its adapter's own matter.**
  One is told by its forge, and one has to ask.
  Review holds the same state either way, and no type of review says which it was.

### GitHub is asked

GitHub has one way to tell: webhooks.
Tom decided against them for now, so GitHub's adapter asks.

What GitHub offers for asking:

| Way | Facts |
|---|---|
| Conditional requests | A request with `If-None-Match` and the `ETag` of the last answer gets `304 Not Modified` when nothing changed, and a `304` with a login does not count against the rate limit. [Best practices](https://docs.github.com/en/rest/using-the-rest-api/best-practices-for-using-the-rest-api). It is REST alone: GraphQL has no such thing. The answers of the search carry no `ETag`, so the lists of what concerns me cannot be asked this way: see [what GitHub answers](#what-github-answers). |
| The events API | It carries `X-Poll-Interval`, and it is "not built to serve real-time use cases": an event is between 30 seconds and 6 hours late. [Events](https://docs.github.com/en/rest/activity/events). |
| The notifications API | It carries `X-Poll-Interval` too. It needs a classic token, and it tells me nothing of what I did myself: an agent under my login is me. [Notifications](https://docs.github.com/en/rest/activity/notifications). |
| GraphQL | Queries and mutations, and no subscriptions. One query answers a whole question, and costs points every time: one point for a page of both lists, of 5,000 an hour. |
| The rate limit | 5,000 requests an hour for a login, and 30 searches a minute. [Rate limits](https://docs.github.com/en/rest/using-the-rest-api/rate-limits-for-the-rest-api). |

What is left to choose is when the adapter asks while a screen stays open.

| Option | Asks | What I see | Costs |
|---|---|---|---|
| **On events** | When something says that I look: see the table below. Never by the clock. | What GitHub said at my last look. The inbox says `GitHub · as of 14:02`. While a screen stays open and I do nothing, it goes stale: a push or a check that finishes shows at the next event. | Nothing while nothing happens. |
| At an interval, while followed | Every minute or so, with conditional requests, while the inbox or a review screen is followed. | A row is at most one interval behind, also while I do nothing. | A timer, which is the polling Tom ruled out. It wakes komrade once a minute while HQ is open, for answers that are nearly all `304`. |

**Tom decided: on events, with no timer.**
It is what "only when I am looking" asks for, and the staleness has a name on the screen.
The second option fits behind the same contract, and so does a bot that listens to GitHub's webhooks: either can replace this adapter later, and nothing in review changes.
Nothing is designed for them now.

A question goes to GitHub at these moments, and at the others that [GitHub's feed](../domains/changes.md#githubs-feed) lists:

| Event | The adapter asks |
|---|---|
| The inbox gets its first follower: HQ opens | Which open pull requests I opened, and which ask for my review. |
| The window of HQ comes to the front | The same. The app sends `refresh` for it. |
| A review screen opens: a change gets its first follower | The same, unless a round runs, so that pull request arrives with every other one. Then its description, its checks one by one and its timeline. |
| I press refresh | Everything above, for what is followed. |
| I type a number or a link to [start a workspace](../domains/hq.md#the-smart-input) | What has that number in the repositories of the project: one query, once I stop typing. |

Asking for the pull requests that concern me is one **round**, which ends with one delivery.
A round is one GraphQL query, and one more for each further page of a list:

| The query asks for | As |
|---|---|
| The open pull requests I opened, drafts among them. | A search, `is:pr is:open author:@me`, the one that changed last first. |
| The open pull requests that ask for my review, by my name and not through a team. | A search, `is:pr is:open user-review-requested:@me`. |
| Each of them whole. | Its repository, number, title, author, state, whether it is a draft, its head and base branch, its head commit, whether it comes from a fork, when it changed, and how its checks stand: its check runs and its statuses, counted by state. |

- **A page is 100 pull requests of each list**, and a round reads pages until both lists end or `review.pull_request_limit` is reached.
  What I opened comes first, and a pull request that is on both lists is mine.
- **A round reads everything again.**
  The feed holds nothing between two rounds, so there is nothing to keep in step with GitHub.
- **A round that is asking is not asked twice.**
  An event that arrives while a round runs starts no second one.
  When review tells the feed to rest, the round is given up.
- **What goes stale, plainly**: with a review screen open and nothing pressed, a new push and a check that finishes are not seen.
  Coming back to the window, or pressing refresh, brings them.
- **The adapter obeys what GitHub says about waiting**: a `Retry-After`, a rate limit that ran out, which GraphQL also says with the status `200` and an error in place of the data.
  Review hears that the forge asks to wait, and the next event after that wait asks again.
- **It hands review the whole set after each answer**, so review cannot tell that it was asked.
- **How it speaks HTTP is `komrade_github`'s own matter.**
  That crate is where GitHub lives, with the login of `gh`.
  It keeps one HTTP client, and asks `gh auth token` for the token: when it is first asked something, and again as a round begins, when it is asked whether a pull request can be merged, which it is right before each merge, and after GitHub refused the token it holds.
  So the lists and a merge are those of the account that `gh` is switched to, and after `gh auth switch` a refresh brings the lists of that one.
  `gh` has ten seconds for it.
  The token stays in memory.
  It does not start `gh` for each question: it reads the status and the headers of an answer to know how long to wait, and it keeps one connection.
  What the session picker reads still goes through `gh`, as before.

### What GitHub answers

This design first assumed conditional requests over REST for every question.
[Step 10](../plan.md#what-is-built) asked GitHub, with a single request for each line:

| Asked | Found |
|---|---|
| Does a search answer a conditional request with a `304`? | No: `GET /search/issues` answers with no `ETag`, and with `Cache-Control: no-cache`. |
| Does one pull request? | Yes: `GET /repos/{owner}/{repo}/pulls/{number}` has an `ETag`, and its `304` left `X-RateLimit-Used` where it was. |
| Do the check runs of a commit? | Yes, with a weak `ETag`, `W/"…"`. |
| Does a push move the `updated_at` of a pull request? | Yes: a pull request whose last event was a commit had an `updated_at` five seconds after that commit. |
| Does one GraphQL query answer both lists, each pull request whole, with its checks? | Yes, for one point of the 5,000 an hour. |

| Way | A round costs |
|---|---|
| REST, with conditional requests | Two searches that are never a `304`, then a request for each pull request that changed and one for the checks of each head: 2 + N + N requests the first time, some at once, and 2 + N after that, the N being `304`s. The adapter has to hold what it read, with its tags, in step with GitHub. |
| **GraphQL** | One query for every 100 pull requests of a list, at a point each. The adapter holds nothing. |

**Tom decided: GraphQL.**
GitHub is asked on events alone, a few times an hour, so a `304` would spare little, and the lists cannot have one.
The points are spent each time, and they are far from the limit.

### Forgejo tells

A Forgejo on the home network reaches the daemon, so it pushes.
Its adapter, [later](../plan.md#28-forgejo), is the same contract filled the other way.

- **The daemon serves one route for webhooks**, on a listener of its own that the home network reaches.
  It checks the signature of each delivery against the secret of its hook, and hands it to the adapter of its forge.
- **The adapter asks once when it starts to work**, for the pull requests that concern me, and applies each delivery to the set it holds after that.
- **A delivery that never arrived is healed by asking.**
  A laptop sleeps and leaves the house, and a forge does not send a failed delivery again.
  The adapter asks once more whenever it starts to work and whenever I press refresh.
- **It never asks at an interval.**

## 3. Work only while someone looks

| While | Runs |
|---|---|
| HQ is closed | No forge is asked, and nothing is fetched. What was known is kept in the archive. The workspaces still state their rows when a workspace or a session changes: that reaches no forge. |
| The inbox is followed | The feeds work: which pull requests there are, with their titles, their heads and how their checks stand. GitHub's is asked when HQ opens, when its window comes to the front and when I refresh. Forgejo's is told. |
| A review screen opens | For that one pull request: its forge is asked for it, its description, checks and timeline are read, and its head is fetched into review's clone when the clone does not have it. For a branch with no pull request: no forge is asked, and the branch is fetched from the clone on the machine that its row names. |
| A review screen stays open | A forge that tells keeps it current. GitHub is asked again when the window comes to the front and when I refresh. |
| A review screen closes | Nothing more is done for that pull request. What was read stays, so it opens at once next time, and without the internet. |

HQ follows the inbox while it has a window on the screen.
There is one review screen, and it is about the selected row, so it opens when the selection comes to a row and closes when the selection leaves it.

### How HQ says which review is open

| Option | How | Costs |
|---|---|---|
| Two operations, `open` and `close` | The app tells review when a screen opens and when it closes. | An app that crashes never closes. Review would have to tie what is open to a connection, which an operation does not have. |
| A message on the inbox stream | The app writes "I look at this change" on the stream it follows. | A live stream carries messages one way today. Review would keep state for each client. |
| **A stream for each open change** | The app follows a second live stream, the one of that change. Following is the signal, and the end of the stream is the end of looking. | The control plane gains a stream that is named by a subject. |

**Tom decided: a stream for each open change.**

- **Following is looking.**
  The control plane counts the followers of each change, as it counts the followers of the inbox.
  A screen that closes, an app that quits and an app that crashes all end the stream, so nothing can stay open by mistake.
- **The content of a change arrives as a stream**: a snapshot of its description, its checks, its timeline, its commits and its files, and then what changes.
  The app no longer asks for content, and asks again when the inbox says that something moved: `get-content` goes.
- **Review tells each feed which pull requests are followed**, and the feed of a forge that has to ask asks about one when it joins that set.

The control plane changes in one place: a feature may serve, next to its one live stream, a live stream for each **subject** it names.
A subject stream has the same messages, the same backlog and the same count of followers, for each subject by itself.
[The control plane](control-plane.md#subject-streams) describes it.

## 4. Where a diff comes from

| Option | Gives | Costs |
|---|---|---|
| The forge's API | Nothing to keep on disk. | The internet for every diff. The diff of now alone, so "new since my last look" needs a copy of every diff I saw. A list of files stops at 3,000. |
| **Git, in a clone that review keeps** | Every diff, of any size, between any two commits that were fetched, with no network. | A clone on disk for each repository, and one fetch for each new head. |
| Git, in the clones I work in | No second clone. | komrade would write refs into my clones, and would have to find them, which is the scanning that is ruled out. |

**Tom decided: git, in a clone that review keeps.**

- **Review keeps one bare clone for each repository** that has a pull request I opened a screen of, in komrade's data directory.
  Review alone writes it, and it writes into no clone of mine.
- **A head is fetched once.**
  A forge keeps the head of a pull request under a ref of its own: `refs/pull/<number>/head` on GitHub, and the same on a Forgejo.
  The adapter of a forge names that ref and the address of the repository with each pull request, so review knows no forge's layout.
  Review fetches that ref and the base branch, and keeps each head it fetched under a ref of the clone, so it stays.
- **A diff is read between the merge base and the head**, as a forge shows it.
- **A fetch happens when someone looks**: when a review screen opens on a head the clone does not have, and when that head moves while the screen is open.
  For the unread pull requests of the inbox, review [fetches ahead](../domains/reviewing.md#content), as many as `review.fetch_ahead` says, so they open at once and work on a train.
- **Without the internet**, every head that was fetched has its diff, and what is new since my last look.
  A head that was never fetched says so.
- **A pull request from a fork has its head in the same place**, so its diff is read the same way.

`komrade_review_git` is the adapter that keeps these clones, through `komrade_git`.
It fills a contract of review, `Clones`.

Every diff is now between two commits that a clone keeps.
The [seen mark](../domains/reviewing.md#seen-mark) therefore names commits, and keeps no diff of its own: [step 18](../plan.md#18-new-since-my-last-look) builds it so.

### A branch with no pull request

A row can name a branch that no forge knows a pull request of: a session that pushed nothing yet, a worktree made by hand, a repository with no forge.
Tom decided that it shows its diff too.

- **The source of the row says where git finds the branch**: the git directory of its clone, which the machine of its workspace knows already, and the ref.
- **Review fetches it into its own clone** when the change gets its first follower, and when I refresh while it is followed.
  That needs no network.
- **Its diff is against the base that its row states.**
- **It reads commits, and no working tree**, and it writes nothing into a clone of mine.
- **As decided then, such a change was never unread**, and a pull request took over once there was one.
  Since 2026-12-07 it is unread like any other, because its source states its head, and with a pull request the screen shows the [head](../domains/changes.md#heads) that HQ follows with.

This revises "nothing reads the git state of a worktree", for commits alone.
[Changes](../domains/changes.md#a-branch-with-no-pull-request) has it in full, and it is [built](../plan.md#what-is-built).

## 5. What changes in what is merged

Steps 6, 7 and 8 are merged: the control plane, review as a state machine, and review on the control plane.
None of them has a timer.
What goes is reading the git state of a worktree, and what changes is shape.

### What goes

| Where | What | Why |
|---|---|---|
| `komrade_review` | The contract `LocalChanges` and `LocalChangesError`. | Nothing reads a working tree. Diffs are a later step, from review's own clones. |
| `komrade_review` | `Checkout`, `CheckoutId`, `CheckoutState`, `WatchedCheckout`, `LocalChange`, `ProjectLabel`. | Review knows no worktree: a source states rows. |
| `komrade_review` | `Input::CheckoutsChanged`, `Input::LocalChangesChanged`, `Input::LocalChangesFailed`, `Output::WatchCheckouts`. | The same. |
| `komrade_review` | `Change` with its two sides, `Entry`, a group for each repository, and `Reason`. | The inbox is rows in groups that a source names. |
| `komrade_review` | `PullRequestFeed::follow`, `Output::Watch`, and watching a repository. | The forge says which pull requests concern me. |
| `komrade_review` | `FeedError::NotFound`, and the repository in every `FeedError`. | A feed speaks for a forge, and the edge knows which. |
| `komrade_review` | `ForgeStatus`, with `NoForge`, on a group, and `Review::watched`. | The status is one of a source of the inbox. |
| `komrade_review_api` | `RepositoryInbox`, `Entry`, `LocalState`, `Checkout`, `Reason`, `ForgeError::NotFound`, and the messages `repository-changed` and `repository-removed`. | They carried the above. |
| `komrade_review_server` | `ReviewContext::LocalChanges`, the task that follows it, and `ReviewServer::checkouts_changed`. | The same. |
| `komrade_review_memory` | `MemoryLocalChanges`. | The same. |
| `komrade_daemon` | `SessionsEvent`, `SessionCheckout`, `FeatureEvent::Sessions`, and their arm of `route`. | A source reaches review through its contract, as a forge does, and not over the bus. |

### What changes

| Where | Now | Becomes |
|---|---|---|
| `komrade_review`: the inbox | Groups by repository, each with the status of its forge, and entries with a reason. | `Inbox { sources, groups }`, `Group { id, title, rows }`, `Row { id, title, badges, attachments, children }`, and `Attachment`: a session, a worktree, a branch, a pull request. |
| `komrade_review`: what a source states | Checkouts, handed in by the daemon. | `RowSource`, a stream whose `next` yields `RowsStated`: the whole set, its moment, and whether the source looked everywhere. `Input::RowsStated` names its source. An older set than the one held is left out. |
| `komrade_review`: a change | A checkout, a pull request, or both, with the state git read. | A `ChangeId`, the branch that is attached to a row. `ReviewEvent`s are about the changes that rows name, and `PullRequestChanged` says what became of the pull request, with its number. |
| `komrade_review`: `PullRequestFeed` | `follow`, `work`, `rest`, `ask_now(repository)`, `next`. | `work`, `rest`, `look_at(pull requests)`, `ask_now()`, `next`. |
| `komrade_review`: `Delivery` | Every open pull request of one repository. | Every open pull request that concerns me on one forge, by its host, a `ForgeHost`. |
| `komrade_review`: `PullRequestSummary` | — | It gains its `repository`, how it concerns me, and where git fetches it: the address of its repository and the ref of its head. |
| `komrade_review`: `Input` and `Output` | `Output::AskNow(repository)`, `Input::FeedFailed(error)`. | `AskNow` names a host, `FeedFailed` names the host next to the error. New: `Input::ChangeFollowersChanged`, and `Output::LookAt`, which hands each feed the pull requests that are followed. |
| `komrade_review`: what a forge said | Held for each watched repository. | Held for each forge. Its status is a source of the inbox. |
| `komrade_review_api` | An entry has a reason, a local state and its checkouts. `refresh` reads the checkouts again. | The same generic inbox as review's, as wire types of its own. Its messages are `sources-changed`, `group-changed` and `group-removed`. An attachment of a kind that a client does not know reads as unknown. `refresh` asks the forges, and no source of rows. Later, the change as a subject with its live state. |
| `komrade_review_server` | It splits the watched repositories by host. | Its context holds the sources of rows and the forges, each with its title. It follows each, and serves the stream of each followed change. |
| `komrade_review_memory` | `MemoryFeed` delivers repositories. | It delivers the pull requests of a forge. `MemoryRows` states the rows it is told. |
| `komrade_daemon` | It states checkouts on its bus, for `komrade-dev` alone. | `CheckoutReporter` is a `RowSource`: the workspaces and worktrees of the projects, their sessions, and what only the overview knows, as rows. |
| `komrade_control_api`, `_server`, `_client` | One live stream for each feature. | Also a live stream for each subject of a feature: see [how HQ says which review is open](#how-hq-says-which-review-is-open). |
| The specs | `review.checkout_interval`, `review.local_change_interval`, `review.poll_interval`. | All three are gone. Review has no interval. |

`CheckoutReporter` was the source of rows until the feature `workspaces` states them: [phase A of the plan](../plan.md) replaces it.

[Step 10](../plan.md#what-is-built) makes these changes, but for what a followed change needs.
The subject streams of the control plane arrive with [step 11](../plan.md#what-is-built).
`look_at`, `Input::ChangeFollowersChanged`, `Output::LookAt` and the change as a subject arrive together, with [step 13](../plan.md#what-is-built).
Until then `PullRequestFeed` is `work`, `rest`, `ask_now()` and `next`.

How a summary says that it concerns me has one more case than the table shows: `concern` is empty for a pull request that a feed brings without it concerning me.
GitHub's feed brings none.

### What stays

| Part | Why it is still right |
|---|---|
| `komrade_review` as one state machine, with `handle`, `Input` and `Output` | It reads no clock and asks nobody. |
| `ChangeId`, a repository and a branch | A row and a pull request are joined by it, stacks are built from it, and marks and reviews are kept under it. |
| `PullRequestFeed` as a stream, with `work`, `rest` and `next` | It is what lets one adapter ask and another be told. |
| How branches are stacked, and `ReviewEvent` | Unchanged. |
| The inbox as the live state of review, sent part by part | Unchanged: a part is a group now. |
| `komrade_events`, the bus in the daemon, and `route` | They carry review's events for whoever comes, and those of the features `workspaces` and `sessions`, in `komrade_daemon`. |
| Operations, revisions, backlogs and followers of the control plane | Unchanged. A subject stream uses them as they are. |

### What is new

| Crate | Holds |
|---|---|
| `komrade_review_github` | GitHub's feed: which requests an event leads to, and what an answer changes in the set it holds. That is sans-IO code. The requests go through `komrade_github`. It has no timer. Built in [step 10](../plan.md#what-is-built). |
| `komrade_review_git` | Review's clones, through `komrade_git`: it fetches the head of a pull request, and reads the commits and the diff between a base and a head. It fills the contract `Clones`. It reads no worktree. |
| `komrade_review_forgejo`, later | Forgejo's feed, from webhooks. |

## 6. The plan

[The plan](../plan.md) has the steps in full: phases A to F, and the review track next to them.

| Step | Delivers | Was |
|---|---|---|
| 10 | Pull requests from GitHub: a generic inbox that sources fill, the sessions and worktrees as its rows, and GitHub asked when I look. Reading the git state of a worktree leaves the merged code. | 12. What 10 was is gone. |
| 11 to 15 | The review screen as a stream: subject streams on the control plane, review's clones, the change as a subject, its commits and files from git, and the app that follows the change I look at. | New, and part of 10 and of 13 |
| 16 to 20 | The archive and what the forges last said, read and unread, what is new since my last look, fetching ahead, and undo. | 11 |
| 21 | The overview of a pull request: description, checks, timeline. | 13 |
| 22 | A branch with no pull request: its diff, from the clone on the machine. | New |

- **The review track keeps its order, and waits for none of the phases.**
  Read and unread (17), new since my last look (18), fetching ahead (19), undo and redo (20), the overview of a pull request (21), a branch with no pull request (22), reviews (23), merging (26) and Forgejo (28).
- **The rows come from the feature `workspaces` with phase A**, which replaces `CheckoutReporter`.
- **Steps 24, 25 and 27, the sessions feature and the fleet in the inbox, are replaced by phases A and F.**
- **Panels, focus mode and `⌘K` (step 4) come with phase A**, with [the main screen of HQ](../plan.md#the-main-screen).

The steps were four, 11 to 14, when this document was written, and were written again as these twelve once the inbox was generic and the app was a crate for each feature.
Forgejo is [step 28](../plan.md#28-forgejo), and can be built once steps 13 and 21 are.
The step that read the diff of a worktree on another machine is gone, and so is the step for GitHub's webhooks.

## Where a clock is involved

Nowhere in review, and in one place of the daemon: after I chose Start polling.

| Part | When it works |
|---|---|
| The workspaces and the sessions, as sources of rows | When a workspace or a session changed, and once when it is first followed. Review adds no timer. |
| GitHub's adapter | On an event that says that I look. It has no timer, and what it holds is as of the last event. |
| The daemon, after I chose Start polling in the menu bar | It has the forges asked at once and every five minutes, for [`idle_after`](fleet.md#active-and-idle) from then, and only while neither HQ nor the picker is open. |
| Forgejo's adapter | When its forge tells it, and once when it starts to work. |
| Review's clones | When a review screen opens on a head they do not have, and ahead of time for a few unread ones, on a delivery. For a branch with no pull request: when its review screen opens, and when I refresh while it is open. |
| The control plane's pings | As today. They are about the connection, and carry no question. |

- **The forges are asked on events alone**, also in the time that the daemon stays active after I looked at HQ or the picker, or after it began.
  A look that ended asks for nothing new, and the next one has them asked at once.
- **Start polling is the one exception**, because I ask for it: it says to keep everything current while nothing is open, and then no event says that I look.
  It ends by itself, and Stop polling ends it at once.

## Questions for Tom

Tom answered these on [the data-flow page](../review-data-flow.html), on 2026-12-04, each as it was recommended.
[What he settled](../open-questions.md#by-tom) records them.

| Question | Answer |
|---|---|
| Is it right that GitHub goes stale while a screen stays open and I do nothing? | Yes. GitHub is asked on events alone, and the inbox says `as of 14:02`. |
| Which pull requests ask for my review: the ones that name me, or also the ones that name a team I am in? | The ones that name me. |
| May review fetch the commits of unread pull requests before I open them? | Yes, 10 of them, until `review.fetch_ahead` says another number. |
| Should following the inbox wake the overview? | No, not now. |
| May review keep its own bare clone of a repository, for its diffs? | Yes. |
| How does HQ say which review is open? | By following the stream of that change. |
| Does a branch with no pull request show a diff? | Yes, from the commits that the clone on this machine has. |

These are left, each with its recommendation:

1. **Where is the convention for agents written: open a draft at once, push as you go?**
   **Recommendation: in the instructions each repository gives its agents, and nowhere in komrade's code.**
2. **Is a webhook from the Forgejo straight to the laptop good enough?**
   A delivery is lost while the laptop sleeps or is elsewhere, and it is healed when HQ starts to follow and when I press refresh.
   A small receiver that is always on would lose none.
   **Recommendation: yes, straight to the daemon, and the receiver only if it bites.**
3. **Is the row of `main` wanted?**
   The worktree of `main` is a row, as the session picker lists it, and nothing hangs under it.
   The filter for rows with a pull request hides it, once the app has that filter.
   **Recommendation: yes, it is a row.**
4. **May the remote of a clone be read to name its repository?**
   The overview knows a clone by its directory, and a pull request names its repository on the forge.
   The remote `origin` is read once for each clone, when it is first seen.
   **Recommendation: yes. There is no other way to join the two.**
5. **Is one row for a worktree right, with its sessions attached?**
   The other way is a row for each session, and a worktree with two sessions twice.
   **Recommendation: one row for a worktree.**

## Sources

- GitHub, [Best practices for using the REST API](https://docs.github.com/en/rest/using-the-rest-api/best-practices-for-using-the-rest-api): conditional requests, the `304` that does not count, and "subscribe to webhook events instead of polling".
- GitHub, [Rate limits for the REST API](https://docs.github.com/en/rest/using-the-rest-api/rate-limits-for-the-rest-api): 5,000 requests an hour, and the secondary limits.
- GitHub, [REST API endpoints for events](https://docs.github.com/en/rest/activity/events): `ETag`, `X-Poll-Interval`, and the latency of 30 seconds to 6 hours.
- GitHub, [REST API endpoints for notifications](https://docs.github.com/en/rest/activity/notifications): `Last-Modified`, `X-Poll-Interval`, and the reasons of a notification.
- GitHub, [Forming calls with GraphQL](https://docs.github.com/en/graphql/guides/forming-calls-with-graphql): queries and mutations alone.
- GitHub, [Rate limits and query limits for the GraphQL API](https://docs.github.com/en/graphql/overview/rate-limits-and-query-limits-for-the-graphql-api): 5,000 points an hour, and a limit that ran out is said with the status `200` and an error.
- GitHub, [Searching issues and pull requests](https://docs.github.com/en/search-github/searching-issues-and-pull-requests): `author:@me`, `review-requested:@me`, which includes my teams, and `user-review-requested:@me`, which does not.
- GitHub, [Checking out pull requests locally](https://docs.github.com/en/pull-requests/collaborating-with-pull-requests/reviewing-changes-in-pull-requests/checking-out-pull-requests-locally): `git fetch origin pull/ID/head`, and that the refs under `refs/pull/` cannot be written.
- GitHub, [REST API endpoints for pull requests](https://docs.github.com/en/rest/pulls/pulls): the list of files of a pull request stops at 3,000.
- GitHub, [Handling failed webhook deliveries](https://docs.github.com/en/webhooks/using-webhooks/handling-failed-webhook-deliveries): a forge does not send a failed delivery again by itself. It is why a missed webhook is healed by asking.
