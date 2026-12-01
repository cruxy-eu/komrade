# Where review gets its data

Review shows the pull requests I have to look at, and what each one changes.
This document says where it learns that from: what makes a row of the inbox, how a pull request reaches komrade, what runs while I look and what does not, and where a diff is read.

Tom decided the frame, and this document designs inside it.
The other specs are written as it says; where one still says otherwise, this document holds.
[Questions for Tom](#questions-for-tom) lists what is left for him.

## What Tom decided

| Decision | Means here |
|---|---|
| **Pull requests only.** | The inbox and the review screen are built from the pull requests of GitHub and of a Forgejo. Nothing watches a file system, installs a git hook or reads a worktree to find or follow a change. |
| **An agent is followed through a draft pull request.** | An agent opens a draft as soon as it starts, and pushes as it goes. That is a convention for the agent, and komrade only has to show drafts. |
| **Inside komrade everything is a stream.** | A feed hands review what changed, and the control plane streams it to HQ. Nothing inside komrade asks again and again. |
| **No GitHub webhooks.** | GitHub cannot tell komrade anything, so GitHub is asked. That is polling, and this document calls it that. |
| **A Forgejo at home may push.** | Its webhooks reach the daemon on the home network. It is the push case of the same contract. |
| **Work only while someone looks.** | A forge is asked about the inbox while the inbox is followed, and about one pull request while its review screen is open. Otherwise nothing runs. |
| **Diffs work without the internet.** | The commits of a pull request are fetched into a clone on the machine, once, and read there. |
| **The session picker stays as it is, and the fleet is set aside.** | `komrade-session-picker`, the overview, the workspace of `komrade-machine` and the cache of `komrade-github` are not read and not changed. One machine. |

## The design in short

| Question | Answer |
|---|---|
| [What the inbox is built from](#1-the-inbox-is-pull-requests) | The open pull requests that concern me: the ones I opened, drafts among them, and the ones that ask for my review. |
| [How pull requests arrive](#2-how-pull-requests-arrive) | Through one contract, the feed, which is a stream. GitHub's adapter fills it by asking GitHub with conditional requests, at an interval, while someone looks. Forgejo's adapter fills it from webhooks. Review cannot tell the two apart. |
| [What runs when](#3-work-only-while-someone-looks) | Nothing while HQ is closed. The list of pull requests while the inbox is followed. The whole of one pull request while its review screen is open, which HQ says by following a stream of that change. |
| [Where a diff comes from](#4-where-a-diff-comes-from) | Git, in a clone that review keeps itself: it fetches `pull/N/head` once for each new head, and every diff after that needs no network. |
| [What changes in what is merged](#5-what-changes-in-what-is-merged) | Everything about local checkouts goes. The feed changes shape, and the control plane gains a stream for one subject. |
| [The plan](#6-the-plan) | Steps 10 to 14 are new, and milestone 1 ends with step 14. |

```mermaid
flowchart LR
  GH(["GitHub<br/>cannot push"])
  FJ(["Forgejo, at home<br/>pushes"])

  subgraph daemon["komrade daemon"]
    AG["GitHub's adapter<br/>komrade_review_github<br/>asks while someone looks"]
    AF["Forgejo's adapter, later<br/>komrade_review_forgejo<br/>takes webhooks"]
    CL["Review's clones<br/>komrade_review_git<br/>one bare clone for each repository"]
    RV["Review<br/>the state machine"]
    CP["Control plane"]
  end

  subgraph hq["HQ"]
    INBOX["Inbox<br/>follows the inbox"]
    SCREEN["Review screen<br/>follows one change"]
  end

  AG -.->|"conditional requests, every poll interval"| GH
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
 GitHub ◀┄┄ conditional requests, every poll interval, while someone looks ┄┄ GitHub's adapter ══ Delivered ══╗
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

## 1. The inbox is pull requests

A row of the inbox is a pull request.
Review still calls it a [change](../domains/changes.md#change), the work on one branch of a repository, and names it by its repository and its head branch: that is what stacks are built from, and what marks and reviews are kept under.

- **A pull request concerns me** when I opened it, or when it asks for my review.
  My agents push under my login, so their pull requests are mine.
  The forge decides this, so review keeps no list of repositories.
- **A draft is a row like any other**, marked as a draft.
- **Nothing local makes a row.**
  A session or a worktree without a pull request is not in the inbox, and nothing looks for one.
- **Stacks stay as they are**: a pull request whose base is the head branch of another is stacked on it.

### Following an agent

An agent that opens a draft pull request when it starts, and pushes as it goes, is in the inbox from its first push.
Each push moves its row, and its diff is the one of what it pushed.

komrade needs nothing new for it: a draft is an open pull request, and the feed brings it.
The convention is the agent's, written where the agent reads its instructions, such as the `AGENTS.md` of a repository:

- Make a first commit, push the branch, and open a draft pull request at once.
  A forge refuses a pull request whose branch has no commit of its own, so the first commit comes first.
- Commit and push after each step of the work.
- Mark the pull request as ready when the work is done.

What this gives up, plainly:

- Work that is not pushed is not seen: an uncommitted edit, and a commit that stayed on the machine.
- An agent that does not follow the convention is not in the inbox until it opens a pull request.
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
| A delivery. | Every open pull request that concerns me on its forge, as the forge has them now. Review replaces what it held. |
| A failure. | I am not signed in, the forge asks to wait, or it cannot be reached. What was known stays. |

- **A delivery is the whole of one forge**, so one that arrives twice, late or out of order changes nothing wrong.
- **How a feed knows is its adapter's own matter.**
  One is told by its forge, and one has to ask.
  Review holds the same state either way, and no type of review says which it was.

### GitHub is asked

GitHub has one way to tell: webhooks.
Tom decided against them for now, so GitHub's adapter asks.
This is polling, behind a contract that is a stream.

What GitHub offers for asking:

| Way | Facts |
|---|---|
| Conditional requests | A request with `If-None-Match` and the `ETag` of the last answer gets `304 Not Modified` when nothing changed, and a `304` with a login does not count against the rate limit. [Best practices](https://docs.github.com/en/rest/using-the-rest-api/best-practices-for-using-the-rest-api). It is REST alone: GraphQL has no such thing. |
| The events API | It carries `X-Poll-Interval`, and it is "not built to serve real-time use cases": an event is between 30 seconds and 6 hours late. [Events](https://docs.github.com/en/rest/activity/events). |
| The notifications API | It carries `X-Poll-Interval` too. It needs a classic token, and it tells me nothing of what I did myself: an agent under my login is me. [Notifications](https://docs.github.com/en/rest/activity/notifications). |
| GraphQL | Queries and mutations, and no subscriptions. One query answers a whole question, and costs points every time. |
| The rate limit | 5,000 requests an hour for a login, and 30 searches a minute. [Rate limits](https://docs.github.com/en/rest/using-the-rest-api/rate-limits-for-the-rest-api). |

**The adapter asks the pull request endpoints with conditional requests, every `review.github.poll_interval`: 60 seconds until someone sets it.**

- **The two endpoints that name an interval do not tell what review needs.**
  Events come too late, and notifications leave out my own agents.
  So the interval is komrade's own setting.
  The adapter obeys every `X-Poll-Interval`, `Retry-After` and rate limit header that an answer does carry, and waits as long as it says.
- **It asks only while someone looks**, and only for what they look at:

  | While | It asks, each interval |
  |---|---|
  | Nobody follows review | Nothing. |
  | The inbox is followed | Which open pull requests I opened, and which ask for my review: two requests. For each pull request whose checks still run: how they stand. |
  | A review screen is open | That pull request, and the checks of its head: two requests. |

- **Nearly every answer is a `304`**, which costs no rate limit and carries no body.
  A pull request that changed is read once more in full.
  An hour with HQ open is a few hundred requests of the 5,000, and far fewer that count.
- **It hands review the whole set after each change**, so review cannot tell that it was asked.
- **How it speaks HTTP is `komrade-github`'s own matter.**
  That crate is where GitHub lives, with the login of `gh`.
  Starting `gh` for every request is a process each time; keeping one HTTP client with the token `gh` hands out is cheaper, and [step 10](../plan.md#10-pull-requests-from-github) decides.

The trade-off, for Tom:

| It gives | It costs |
|---|---|
| Nothing to host, no address the internet can reach, no rights on a repository or an organisation. | A row is up to one interval behind GitHub. A check that finishes shows within a minute, and not at once. |
| It works for every repository I can read, also where I am no admin. | komrade wakes once a minute while HQ is open, and does nothing while it is closed. |

A bot that listens to GitHub's webhooks can replace this adapter later, behind the same contract, and nothing in review changes.
Nothing is designed for it now.

[Step 10](../plan.md#10-pull-requests-from-github) checks two things this design assumes: that the list and search endpoints answer a conditional request with a `304`, and that a push moves the `updated_at` of its pull request.
If one does not hold, the adapter asks each pull request of the inbox instead of the lists, which is more requests of the same kind.

### Forgejo tells

A Forgejo on the home network reaches the daemon, so it pushes.
Its adapter, [later](../plan.md#20-forgejo), is the same contract filled the other way.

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
| HQ is closed | Nothing. No forge is asked, and nothing is fetched. What was known is kept in the workspace. |
| The inbox is followed | The feeds work: which pull requests there are, with their titles, their heads and how their checks stand. |
| A review screen is open | For that one pull request: the feed keeps it current, its description, checks and timeline are read, and its head is fetched into review's clone when it moved. |
| A review screen closes | All of that stops for that pull request. What was read stays, so it opens at once next time, and without the internet. |

HQ follows the inbox while it has a window on the screen.

### How HQ says which review is open

| Option | How | Costs |
|---|---|---|
| Two operations, `open` and `close` | The app tells review when a screen opens and when it closes. | An app that crashes never closes. Review would have to tie what is open to a connection, which an operation does not have. |
| A message on the inbox stream | The app writes "I look at this change" on the stream it follows. | A live stream carries messages one way today. Review would keep state for each client. |
| **A stream for each open change** | The app follows a second live stream, the one of that change. Following is the signal, and the end of the stream is the end of looking. | The control plane gains a stream that is named by a subject. |

**Recommendation: a stream for each open change.**

- **Following is looking.**
  The control plane counts the followers of each change, as it counts the followers of the inbox.
  A screen that closes, an app that quits and an app that crashes all end the stream, so nothing can stay open by mistake.
- **The content of a change arrives as a stream**: a snapshot of its description, its checks, its timeline, its commits and its files, and then what changes.
  The app no longer asks for content, and asks again when the inbox says that something moved: `get-content` goes.
- **Review tells each feed which pull requests are followed**, and the feed of a forge that has to ask asks about those.

The control plane changes in one place: a feature may serve, next to its one live stream, a live stream for each **subject** it names.
A subject stream has the same messages, the same backlog and the same count of followers, for each subject by itself.
[The control plane](control-plane.md#subject-streams) describes it.

## 4. Where a diff comes from

| Option | Gives | Costs |
|---|---|---|
| The forge's API | Nothing to keep on disk. | The internet for every diff. The diff of now alone, so "new since my last look" needs a copy of every diff I saw. A list of files stops at 3,000. |
| **Git, in a clone that review keeps** | Every diff, of any size, between any two commits that were fetched, with no network. | A clone on disk for each repository, and one fetch for each new head. |
| Git, in the clones I work in | No second clone. | komrade would write refs into my clones, and would have to find them, which is the scanning that is ruled out. |

**Recommendation: git, in a clone that review keeps.**

- **Review keeps one bare clone for each repository** that has a pull request I opened a screen of, in komrade's data directory.
  Review alone writes it, and it writes into no clone of mine.
- **A head is fetched once.**
  A forge keeps the head of a pull request under a ref of its own: `refs/pull/<number>/head` on GitHub, and the same on a Forgejo.
  The adapter of a forge names that ref and the address of the repository with each pull request, so review knows no forge's layout.
  Review fetches that ref and the base branch, and keeps each head it fetched under a ref of the clone, so it stays.
- **A diff is read between the merge base and the head**, as a forge shows it.
- **A fetch happens when someone looks**: when a review screen opens on a head the clone does not have, and when that head moves while the screen is open.
  For the unread pull requests of the inbox, review fetches ahead, as many as `review.fetch_ahead` says, so they open at once and work on a train.
- **Without the internet**, every head that was fetched has its diff, and what is new since my last look.
  A head that was never fetched says so.
- **A pull request from a fork has its head in the same place**, so its diff is read the same way.

`komrade_review_git` is the adapter that keeps these clones, through `komrade-git`.
It fills a contract of review, `Clones`.

Every diff is now between two commits that a clone keeps.
The seen mark could therefore name commits instead of keeping a diff of its own, and [step 13](../plan.md#13-read-unread-and-since-my-last-look) decides whether it does.

## 5. What changes in what is merged

Steps 6, 7 and 8 are merged: the control plane, review as a state machine, and review on the control plane.
None of them has a timer or reads a worktree, so what changes is shape, and what goes is the local side.

### What goes

| Where | What | Why |
|---|---|---|
| `komrade_review` | The contract `LocalChanges` and `LocalChangesError`. | Nothing reads a worktree. |
| `komrade_review` | `Checkout`, `CheckoutId`, `CheckoutState`, `WatchedCheckout`, `LocalChange`. | There is no checkout. |
| `komrade_review` | `Input::CheckoutsChanged`, `Input::LocalChangesChanged`, `Input::LocalChangesFailed`, `Output::WatchCheckouts`. | The same. |
| `komrade_review` | The local side of `Change`, and its checkouts. | A change is known from its pull request. |
| `komrade_review` | `PullRequestFeed::follow`, `Output::Watch`, and watching a repository. | The forge says which pull requests concern me. |
| `komrade_review` | `FeedError::NotFound`, and the repository in every `FeedError`. | A feed speaks for a forge, and the edge knows which. |
| `komrade_review_api` | `LocalState` and `Checkout` of an entry, `ForgeError::NotFound`. | They carried the above. |
| `komrade_review_server` | `ReviewContext::LocalChanges`, the task that follows it, and `ReviewServer::checkouts_changed`. | The same. |
| `komrade_review_memory` | `MemoryLocalChanges`. | The same. |
| `komrade-daemon` | `SessionsEvent`, `SessionCheckout`, `FeatureEvent::Sessions`, and their arm of `route`. | Review needs nothing from the sessions. |
| `komrade-dev` | Stating the worktrees of its seeded sessions. | The same. It seeds pull requests alone. |

The session of a pull request, as a label on its row and as what `T` opens, comes back with [the sessions feature](../plan.md#16-the-sessions-feature) in milestone 2, as an event that the daemon routes.
Nothing in milestone 1 shows it.

### What changes

| Where | Now | Becomes |
|---|---|---|
| `komrade_review`: `PullRequestFeed` | `follow`, `work`, `rest`, `ask_now(repository)`, `next`. | `work`, `rest`, `look_at(pull requests)`, `ask_now()`, `next`. |
| `komrade_review`: `Delivery` | Every open pull request of one repository. | Every open pull request that concerns me on one forge, by its host. |
| `komrade_review`: `PullRequestSummary` | — | It gains its `repository`, how it concerns me, and where git fetches it: the address of its repository and the ref of its head. |
| `komrade_review`: `Change` | A checkout, a pull request, or both. | Always a pull request. Its identity stays its repository and its branch. |
| `komrade_review`: `Reason` | `Mine` is a checkout of mine. | `Mine` is a pull request I opened. `Asked` is new. `Stacked` and `Below` stay, for a feed that brings more than what concerns me. |
| `komrade_review`: `Input` and `Output` | `Output::AskNow(repository)`, `Input::FeedFailed(error)`. | `AskNow` names a host, `FeedFailed` names the host next to the error. New: `Input::ChangeFollowersChanged`, and `Output::LookAt`, which hands each feed the pull requests that are followed. |
| `komrade_review`: what a forge said | Held for each watched repository. | Held for each forge. The status of a group is the status of its forge. |
| `komrade_review_api` | `Reason` has three values. `refresh` reads the checkouts again. | `Reason` gains `asked`. `refresh` asks the forges. Later, the change as a subject with its live state. |
| `komrade_review_server` | It splits the watched repositories by host. | It hands review the host of a feed that failed, and serves the stream of each followed change. |
| `komrade_review_memory` | `MemoryFeed` delivers repositories. | It delivers the pull requests of a forge. |
| `komrade_control_api`, `_server`, `_client` | One live stream for each feature. | Also a live stream for each subject of a feature: see [how HQ says which review is open](#how-hq-says-which-review-is-open). |
| The specs | `review.checkout_interval`, `review.local_change_interval`, `review.poll_interval`. | The first two are gone with what they timed. The third is `review.github.poll_interval`, and belongs to GitHub's adapter alone. |

### What stays

| Part | Why it is still right |
|---|---|
| `komrade_review` as one state machine, with `handle`, `Input` and `Output` | It reads no clock and asks nobody. |
| `ChangeId`, a repository and a branch | Stacks are built from it, and marks and reviews are kept under it. |
| `PullRequestFeed` as a stream, with `work`, `rest` and `next` | It is what lets one adapter ask and another be told. |
| Stacks, `ForgeStatus`, `ReviewEvent` | Unchanged. |
| The inbox as the live state of review, one message for each repository | Unchanged. |
| `komrade_events`, the bus in the daemon, and `route` | They carry review's events for whoever comes, and the sessions' again in milestone 2. |
| Operations, revisions, backlogs and followers of the control plane | Unchanged. A subject stream uses them as they are. |

### What is new

| Crate | Holds |
|---|---|
| `komrade_review_github` | GitHub's feed: which requests to make while what is looked at, what an answer changes in the set it holds, and how long to wait. That is sans-IO code. The requests go through `komrade-github`. |
| `komrade_review_git` | Review's clones, through `komrade-git`: it fetches the head of a pull request, and reads the commits and the diff between a base and a head. It fills the contract `Clones`. It reads no worktree. |
| `komrade_review_forgejo`, later | Forgejo's feed, from webhooks. |

## 6. The plan

[The plan](../plan.md) has the steps in full.
Steps 1 to 9 do not change.

| Step | Delivers | Was |
|---|---|---|
| 10 | Pull requests from GitHub: the real inbox, kept current while it is followed. The local side leaves the merged code. | 12. What 10 was is gone. |
| 11 | The review screen as a stream: subject streams on the control plane, and the stream of a change that says which review is open. | New |
| 12 | The diff from git: review's clones, and the commits and files of the open change. | Part of 10 and of 13 |
| 13 | Read, unread and since my last look, and the workspace. | 11 |
| 14 | The overview of a pull request: description, checks, timeline. Milestone 1 is reached. | 13 |

Each of these steps follows the one before it.
Reviews and what follows move up by one number: reviews are step 15.
Forgejo is [step 20](../plan.md#20-forgejo), and can be built at any moment after step 11.
The step that read the diff of a worktree on another machine is gone, and so is the step for GitHub's webhooks.

## Where a clock is involved

| Where | What | Says so |
|---|---|---|
| GitHub's adapter | It asks every `review.github.poll_interval`, while someone looks. This is a poll. | The setting has `poll` in its name, and the group of a GitHub repository says when GitHub last answered. |
| A forge that asks to wait | The adapter asks again when the wait the forge named is over. | The group says that it waits, and until when. |
| The control plane's pings | As today. | They are about the connection, and carry no question. |

Nothing else in review runs by the clock: not review itself, not the clones, not Forgejo's adapter.

## Questions for Tom

Each has a recommendation, and none holds up step 10.

1. **Is once a minute right for GitHub, while HQ is open?**
   It is the time a row can be behind, and it is one setting.
   **Recommendation: 60 seconds.**
2. **Which pull requests ask for my review: the ones that name me, or also the ones that name a team I am in?**
   **Recommendation: the ones that name me.**
3. **May review fetch the commits of unread pull requests before I open them?**
   It is what makes a diff open at once, and work without the internet for a pull request I did not open yet.
   It costs a fetch for each new head of up to `review.fetch_ahead` pull requests, while the inbox is followed.
   **Recommendation: yes, 10 of them.**
4. **Is it right that a row shows no session in milestone 1?**
   With pull requests alone, review knows nothing of sessions.
   The session of a pull request comes back with the sessions feature in milestone 2, for the label on the row and for `T`.
   **Recommendation: yes.**
5. **Where is the convention for agents written: open a draft at once, push as you go?**
   **Recommendation: in the instructions each repository gives its agents, and nowhere in komrade's code.**
6. **Is a webhook from the Forgejo straight to the laptop good enough?**
   A delivery is lost while the laptop sleeps or is elsewhere, and it is healed when HQ starts to follow and when I press refresh.
   A small receiver that is always on would lose none.
   **Recommendation: yes, straight to the daemon, and the receiver only if it bites.**

## Sources

- GitHub, [Best practices for using the REST API](https://docs.github.com/en/rest/using-the-rest-api/best-practices-for-using-the-rest-api): conditional requests, the `304` that does not count, and "subscribe to webhook events instead of polling".
- GitHub, [Rate limits for the REST API](https://docs.github.com/en/rest/using-the-rest-api/rate-limits-for-the-rest-api): 5,000 requests an hour, and the secondary limits.
- GitHub, [REST API endpoints for events](https://docs.github.com/en/rest/activity/events): `ETag`, `X-Poll-Interval`, and the latency of 30 seconds to 6 hours.
- GitHub, [REST API endpoints for notifications](https://docs.github.com/en/rest/activity/notifications): `Last-Modified`, `X-Poll-Interval`, and the reasons of a notification.
- GitHub, [Forming calls with GraphQL](https://docs.github.com/en/graphql/guides/forming-calls-with-graphql): queries and mutations alone.
- GitHub, [Searching issues and pull requests](https://docs.github.com/en/search-github/searching-issues-and-pull-requests): `author:@me`, `review-requested:@me`, which includes my teams, and `user-review-requested:@me`, which does not.
- GitHub, [Checking out pull requests locally](https://docs.github.com/en/pull-requests/collaborating-with-pull-requests/reviewing-changes-in-pull-requests/checking-out-pull-requests-locally): `git fetch origin pull/ID/head`, and that the refs under `refs/pull/` cannot be written.
- GitHub, [REST API endpoints for pull requests](https://docs.github.com/en/rest/pulls/pulls): the list of files of a pull request stops at 3,000.
- GitHub, [Handling failed webhook deliveries](https://docs.github.com/en/webhooks/using-webhooks/handling-failed-webhook-deliveries): a forge does not send a failed delivery again by itself. It is why a missed webhook is healed by asking.
