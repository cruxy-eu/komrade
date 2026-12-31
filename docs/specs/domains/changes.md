# Changes, stacks and the inbox

The inbox of this document is review's live state, the data behind the whole list of HQ.
What HQ calls `Inbox` on the screen is [a filter](hq.md#the-inbox-is-a-filter) on that list.

The inbox shows groups of rows that its sources state.
Its rows are my workspaces, under their projects, each with its sessions and its stack, as the features `workspaces` and `sessions` state them.
Review itself is about changes: the work on one branch of one repository.
It knows a change because a worktree of a workspace has its branch, or because a forge delivers a pull request of it.
The inbox maps the changes and my workspaces to items, and git tells what is in each change.

Everything reaches review as a stream, and a forge is asked only when someone looks.
[Where review gets its data](../architecture/sources.md) has the decisions behind the sources, and [the page on changes and items](../changes-and-items.html) the ones that took review and the inbox apart.

This document covers what review knows about many changes at once.
[Reviewing](reviewing.md) covers what it knows about the one I have open.

## Change

A change is the work on one branch of one repository.
Its identity is its [repository](workspaces.md#repository) and its branch: `github.com/cruxy-eu/komrade`, `feature/review/104-control`.
Every operation, every message and every event names it that way.

- **A change is what review works on.**
  A pull request, a diff, a mark and a review hang off it.
- **A change is known while a worktree of a workspace has its branch, or a forge has an open pull request of it.**
  The workspaces state the branches that their worktrees have, and a forge delivers the open pull requests that concern me.
  Either one makes a change known, and review holds one set of them.
- **Review knows no row.**
  Rows, groups and items are words of the [inbox](#inbox) alone.
  Review has no type for them, so no event and no mark can name one, and review never hears what the inbox shows.
- **A change has a pull request, or none yet.**
  A [forge](#forges) tells of the open pull requests that concern me, and each belongs to the change of its repository and its head branch.
  A workspace that pushed nothing has a change with no pull request.
- **A draft is attached like any other.**
  An agent opens a draft when it starts and pushes as it goes, so its item shows its pull request and its checks from its first push.
  That is a convention of the agent, and review only shows the draft.
- **A forge says which commits a change holds, and git says what is in them.**
  A forge never hands over a diff.
- **What a forge said is kept.**
  Review keeps the last answer of every forge in the [archive](reviewing.md#the-archive).
  The archive was called the workspace, and [was renamed](../open-questions.md#by-tom-on-2026-12-11).
  When the forge cannot be asked, the change keeps what was last known, and the inbox says how old that is.
- **Review reads commits, and never a working tree.**
  An edit that is not committed is in no diff.

The same cases, one by one, for the repository `example.com/acme/widgets`:

| The case | Review knows |
|---|---|
| A workspace on `feature/one`, with a pull request. | A change with two [heads](#heads): the local one that the workspace states, and the pushed one that the forge delivers. |
| A workspace on a branch with no pull request. | A change with a local head. It is unread until I read it, and again with each new commit. |
| An agent commits in its workspace, and pushes nothing. | The workspaces state the new head, and review says `ChangeMoved`, for the local head. |
| A workspace with no branch checked out. | Nothing. Its item has no change, and nothing to mark. |
| A rebase in a workspace that stopped, or that takes long. | The change of the branch that is rebased, with its local head from before, until the rebase ends. git has no branch checked out meanwhile. |
| A pull request from `feature/two` asks for my review, and I have no workspace on it. | A change like any other, with a pushed head. It [gets an item](#a-change-with-no-checkout). |
| A pull request in the stack under my item, with no workspace of its own. | A change like any other. It is listed in that stack, and not a second time. |
| I remove the workspace of `feature/one`, and its pull request stays open. | The change stays, and loses its local head. No event says that it left. |
| The pull request merges, and the workspace stays. | `PullRequestChanged`, which says that it went, and then `PullRequestMerged`, with the commit it was merged at. The change keeps its local head. |
| The workspace and the pull request are both gone. | `ChangeLeft`, once every source of checkouts [looked everywhere](../architecture/events.md#what-was-there-before-the-start). The days of `review.keep_marks` count from the moment that review [can tell](reviewing.md#where-marks-are-kept), which waits for the forge as well. |
| A pull request from a fork. | No change: its head branch is in another repository. [Forks](../open-questions.md#pull-requests-from-forks) are open. |

While `git rebase --apply` runs, git says nowhere which branch it rebases, and writes the name only when it stops.
So a change with no pull request can leave when such a rebase takes long, and it is back when the rebase stops or ends.

### Heads

A head is the commit that a change is at.
A change has a local head, a pushed head, or both.

| Head | Is | Who says it | Review hears it | A change has none when |
|---|---|---|---|---|
| **Local** | The commit that a worktree on this machine has its branch at. | The workspaces, with the date of that commit. | When the branch moves, while someone follows the inbox or HQ opens, and when a workspace changed. | No worktree has its branch: a pull request I only review. |
| **Pushed** | The head commit of its pull request. | Its forge, in a delivery. | When the forge delivers: HQ opens, its window comes to the front, I refresh, or I open the change. | No forge has a pull request of its branch: an agent's new worktree. |

- **A head that moves is an event.**
  Review says `ChangeMoved`, with which head it is, its commit and when: the date of the commit for a local head, and what the forge says for a pushed one.
- **Each head is unread or not, by itself.**
  Review works that out from the [read mark](reviewing.md#read-mark) of the change and each of its heads, and keeps none of it.
- **A local head is only as current as the workspaces state it.**
  While someone follows the inbox, an agent's commit shows soon after it is made: see [what wakes the rows](#what-wakes-the-rows).
- **HQ says which head it follows.**
  The option "Unread counts" of the app is what is pushed, or what is here.
  It travels with [the follow of the inbox](../architecture/control-plane.md#the-live-state-of-the-inbox) and with the follow of a change, so the dots and the diff are about the same head.
  An item, and everything else on the inbox, names no head.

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
| `checks` | How its checks stand: how many passed, failed and still run. Not said when the forge did not say them, or not all of them, which is not that there are none. | `8 of 8 passed` |
| `updated_at` | When it last changed on its forge. | `2026-11-28T09:14:02Z` |
| `url` | Its page on its forge. | |
| `concern` | Why it concerns me: I opened it, or it asks for my review. Empty when a feed brings it without it concerning me. | Opened by me |
| `fetch` | Where git finds it: the address of its repository, and the ref its forge keeps its head under. | `refs/pull/104/head` |

- **A pull request concerns me** when I opened it, or when it asks for my review.
  My agents push under my login, so their pull requests are mine.
- **The forge says which pull requests concern me.**
  Review names no repository to it, and keeps no list of repositories.
  GitHub's feed brings no pull request of someone else that asks nothing of me.
  So a workspace of mine on such a branch is a change with no pull request.
  What review learns next to its merges of [such a pull request](#githubs-feed) is attached to the row of the branch, for the session picker alone.
- **A pull request belongs to the change of its head branch.**
  When two open pull requests come from one branch, into two bases, the one with the lowest number is the change's.
- **Review holds open pull requests only.**
  A pull request that is merged or closed leaves with the next delivery of its forge.
  Its change stays for as long as a worktree has its branch.
- **Review learns which pull requests were merged from the branches that my checkouts have, and from a branch that something I do asks about**, whoever opened them: the number, the title, the branch it went into, its address, the moment, and the commit the head was at, which is not the commit that merged it.
  It says `PullRequestMerged` once for each, and the inbox attaches it to [the row of the branch](#what-the-workspaces-state).
  [Archiving a workspace](workspaces.md#the-life-of-a-workspace) needs it.
- **Review answers whether a change was merged at exactly one commit.**
  When what its forge said before says so, it asks nobody.
  Otherwise it asks the forge once, for that branch alone, also when nobody follows the inbox, and waits five seconds at most.
  It answers that the commit was merged, that the forge named no such merge, that the forge gave no answer and why, or that the repository has no forge here.
  What the forge says is kept before anyone is answered, so a merge counts offline and after a restart, also of a branch that no checkout is known to have.
  An answer that comes after those five seconds is kept too.
  Everyone who asks has a question and five seconds of their own: a merge that an older question brings answers them too, but only their own question can say that there is none.
- **A summary is cheap.**
  It is what an item of the inbox needs.
  The description, the checks one by one and the timeline are [content](reviewing.md#content), read for the pull request I have open.

### Where a diff comes from

A diff comes from git, always, in a clone that review keeps itself.

| The head of the change | Its diff | Without the internet |
|---|---|---|
| Was fetched | Git reads it in [review's own clone](#reviews-own-clone), between the merge base of the base branch and the head commit. | It works. |
| Was not fetched yet | Review fetches it when I select the row of the change, and before that for the unread changes it [fetches ahead](reviewing.md#content). | It says that its commits are not on the machine. |
| Is a [local head](#heads) | Git reads it in review's own clone too, fetched from the git directory of my clone on this machine, against the base that its workspace states. | It works: that fetch needs no network. |

A diff is text in the unified format, and nothing after this table knows where its commits came from.

### Review's own clone

Review keeps a bare clone of each repository that has a change I looked at, in komrade's data directory.

- **Review alone writes it**, and review writes into no clone of mine.
  It searches for no clone of mine either: nothing scans for one.
  Where the workspaces say where git finds a branch, review fetches from there, and writes nothing there.
- **A head is fetched once.**
  The summary of a pull request says where git finds it: `refs/pull/104/head` on GitHub, and the same on a Forgejo.
  Review fetches that ref and the base branch, and keeps each head it fetched under a ref of the clone, so an older head stays readable.
  A refresh fetches the base branch again for the head on the screen, since it can have moved, and a second refresh waits for no second fetch.
  Nor does a refresh ask again for a head that is still on its way, from its forge or from my clone.
- **A fetch happens when someone looks.**
  It happens when I select a row whose change has a head the clone does not have, when that head moves or gets another base while the row is selected, when I refresh then, and ahead of time for a bounded number of unread changes.
- **A local head is fetched from my clone on this machine**: from the git directory and the ref that its source names, with no network.
  It is what the count of new commits of a local head needs.
- **It is compared with the nearest of two**: the base as my clone last fetched it from `origin`, and the branch of that name in my clone.
  A workspace [starts from the first](workspaces.md#what-it-starts-from), as the second is often old.
  In a stack that is not pushed yet the second is ahead, or the only one.
  Of the two commits where the head left them, it is the one that has the other in its history.
- **A pull request from a fork is fetched the same way**: its forge keeps its head in the repository it merges into.
- **Every head that was fetched has its diff without the internet**, and what is new since my last look.

Review reaches its clones through a contract, `Clones`, and `komrade_review_git` fills it through `komrade_git`.
`komrade_review_git` is handed a git backend (`GitBackend`), which opens each clone (`GitClone`), so git in memory stands in for it in a test.

| Review asks | The clones answer |
|---|---|
| Fetch this head: its repository, the address and the ref its forge names, its commit, and the branch it merges into. | The commit that the head is compared with: the merge base of the head and that branch. Or why the head is not there. |
| Read this range, from that commit to the head. | Its commits, the oldest first, and its diff as one patch. |
| Read the diff of this range, up to so many bytes. | The patch, or that it has more: reading stops there. |
| Read the file at this path as that head has it. | [The whole of it](#the-whole-of-one-file), or that no file is there. |
| Say which heads you keep, and let go of these. | The heads that it keeps. One that was let go is fetched again when somebody wants it. |
| Count the commits from this commit to that head. | How many commits the head holds that the first one does not. Or that the first is no ancestor of the head: the branch was pushed again. |

- **A pushed head that was fetched from its forge is not fetched again.**
  Asking for it reaches no network, and answers with the same commits.
  That the clone has the commit is not enough: an agent on this machine makes it before it is pushed, and by then the base in the clone may be an old one.
  So a head counts as fetched from its forge once it came together with the base that it is compared with, and a pull request that gets another base has that one fetched.
- **A pushed head that is there waits for no fetch**: it opens while another head of its repository is on its way, or a base that a refresh asked for.
- **The base of a local head is read again each time that the head is asked for**, from my clone and with no network.
- **A local head that is there waits for no fetch either.**
  While another fetch into the clone is on its way, it opens compared with the base as that was last read, and says no moment that it is as of.
  Its base is read once that fetch is over, and the files change when the base moved.
  A new commit that the clone does not have yet waits for its turn.
- **The clones are in komrade's data directory**, under `review/clones`, each at the host, the owner and the name of its repository: `review/clones/github.com/cruxy-eu/komrade.git`.
- **A clone keeps what review looked at under refs of its own.**
  Each head that was fetched is kept under `refs/komrade/heads/<commit>`, so a head that was pushed over stays readable.
  Each base branch is kept as it was last fetched, under `refs/komrade/bases/<branch>`, with a `/` of its name written as `%2F`.
  The commit that the base was at when a pushed head was fetched with it is kept for that head, under `refs/komrade/forge-bases/<commit>/<branch>`.
  The head is compared with that one until a refresh fetches the base again, so what is fetched for another head changes nothing that a pull request shows.
  The base of a local head comes from my clone, which is often behind the forge, so it has refs of its own below `refs/komrade/local-bases`.
  A pull request is never compared with those, or it would show commits of others as its own.
  A clone has no remote and no branch, and it never collects garbage by itself.
- **A head goes when nothing needs it any more**: no [mark](reviewing.md#marks-of-a-change) names it, no change is at it, neither pushed nor local, review holds no files of it, and no [review](reviewing.md#review-log) was made on it whose diff was too large to keep.
  A head that waits to be marked as seen stays too, until its mark is set or refused.
  Review asks a clone once in each run of the daemon which heads it keeps, as soon as it can tell [which changes are gone](reviewing.md#where-marks-are-kept).
  The clone of a repository of which review knows no change and no mark is never asked, so it keeps what it has.
  It does not do that when I set a mark: undo sets the one from before again.
  While a mark or a review log of the repository is there and cannot be read, all its heads stay.
  What goes is the ref: the commits stay in the clone until something collects its garbage, which nothing does before [step 29](../plan.md#29-collecting-the-garbage-of-reviews-clones).
- **A clone that a power cut spoiled is put aside, and fetched anew.**
  Nothing waits for the disk after a fetch, so a cut can leave a file of the clone empty or short, or a lock that nobody holds.
  When something fails in a clone, komrade reads all of it, once in each run of the daemon, also when that did not tell what is wrong.
  It is spoiled only when every file can be read and their bytes are wrong.
  That git refuses the clone is no proof alone: it may have run out of files.
  While a fetch that took too long still writes in the clone, komrade does not look: a lock there may be held.
  A disk that is away or full, a right that is missing, and a forge that does not answer say nothing of the clone, and leave it where it is.
  A spoiled clone gets another name next to the new one, `komrade.spoiled`, and the log of the daemon says so and why.
  komrade never deletes it, and never reads it again.
  Marks, reviews and comments are in the archive, and stay.
  A head that only the old clone had is gone, and a seen mark that names it says that [review's clone lost what I saw](reviewing.md#seen-mark).
- **A clone gets in to its forge as it is told to**, for each forge by its host.
  As the user: with my own git configuration as it is, its credential helpers, its rewritten URLs and its ssh.
  komrade adds only that none of them asks for anything, and that ssh ends.
  That is what a forge gets when nothing else is said.
  Or as komrade: with a token, or with an ssh key and the hosts it knows, that komrade holds for itself, and with none of my configuration, my ssh setup or my agent.
  A forge that komrade is to reach by itself, and was given nothing for, is not fetched from, and says so.
- **A fetch asks for nothing**: no password, no passphrase and no host, neither in a terminal nor in a window.
  Review also fetches while nobody looks, and a question would hold the clone until somebody finds it.
  An address that wants a password that the clone was not given says so in the place of the files.
  What a program of mine asks by itself, such as the agent that holds my ssh key, is not in komrade's hands.
- **A fetch ends.**
  ssh gives up on a connection on which the other side is silent for a minute, as after my Mac slept.
  Whatever else holds it up, a fetch that is not through after 15 minutes failed, and the clone is free for the next one.
- **A fetch brings whole commits.**
  A clone that left the content of files on its forge would ask for it when a diff is read, and a diff must read without the internet.
- **gitoxide does it all, in the daemon's own process**: the fetch, the refs, the merge base, the commits, and the diff, which it writes as the patch that `git diff` writes.
  The one `git` command that is started for a clone is `git credential`, which knows my credential helpers.

A fetch fails in the ways that review says something about:

| Why | Means |
|---|---|
| Unreachable | The forge cannot be reached, or does not let git read this repository: no network, the forge is down, or the login of git has no rights there, which a forge may answer as if it had no such repository. Or it did not send everything in time. |
| No login | The forge wants a login over HTTPS, and git has none that it takes. A forge may say so of a repository that it does not have, too. Over ssh this is not told apart, and counts as unreachable. |
| The ref is not there | The forge no longer has the ref of the head or of the base branch. |
| The head is not there | The ref holds other commits by now, and the head is not among them: the branch was pushed again. The next delivery names the new head. |
| Not configured | komrade is to reach the forge by itself, and holds nothing to get in with. |
| No merge base | The head and its base branch share no history. |
| Failed | The clone could not be made, written or read. |

### The whole of one file

From a diff I open a whole file, and it is read in review's own clone when I do, never before and never with the diff.

- **The commit names the version.**
  The file is asked for by the head and the path that the diff on the screen has, so each line has the number it has in the patch.
  When the branch is pushed again in between, the old head is still read, and still fits the old diff.
- **Only a head that was fetched is read**, and no other commit of the clone.
- **A head that the clone does not have is not held**: review never fetched it as the head of a change, or its clone was deleted since, also while its diff is still on a screen.
  Review itself lets go only of [one that nothing needs](#reviews-own-clone).
  The answer says that the head is not held, and HQ then keeps the diff as it is and says why the file does not open.
  Nothing is fetched for it: the newest head comes with the stream of the change.
- **It is the new side, whole**: what was removed is in the patch.
  A file that the change deleted is not there, and one that it moved is at its new path.
  A file that the change does not touch is read too.
- **A file whose name is not UTF-8 does not open.**
  The diff has its name with what is not UTF-8 replaced, and the commit has no file of that name, so the answer is that no file is there.
- **The text is as git has it, with its line ends.**
  What is not UTF-8 is replaced, as in the diff.
- **What is no text says what it is**: a binary file, by the rule of the diff, a symbolic link with what it points at, and a submodule with its commit.
- *Assumed*: a file of more than 4 MiB is not read, and says how large it is.
- **A path leads nowhere else.**
  It is looked up in the commit and never on the disk, and no link is followed.
- **Nothing of it is kept**: not in the archive, and not in the log.
- **An edit that is not committed is in no file here**, as it is in no diff.

### A branch with no pull request

A worktree can have a branch that no forge delivered a pull request for: a workspace that pushed nothing yet, a branch of its stack that was not pushed, a worktree I made by hand, and every branch of a repository that no forge knows.
Its change is known all the same, with a [local head](#heads), and shows its diff from the commits that the clone on this machine has.

- **The workspaces say where git finds the branch**: the git directory of its clone, which the machine of its workspace knows already, and the ref of the branch.
  It says so in the words a pull request says where its forge keeps its head.
  It also states the head commit of the branch and the date of that commit, read in that git directory.
- **Review fetches that head into its own clone** when the change is followed and its local head is another commit than the clone has, when another base is stated for it, when I refresh while it is followed, and [ahead](reviewing.md#content) while it is unread.
  That fetch is from one directory of the machine into another, and needs no network.
- **Its diff is against the base that its workspace states.**
  A branch that has no base stated says that there is nothing to compare its branch with.
- **Its files are as of the moment that review fetched them**, and [HQ says when](hq.md#changes).
- **Review reads commits, and no working tree.**
  An edit that is not committed is in no diff, and nothing is written into a clone of mine.
- **Such a change is unread like any other.**
  Its workspace says when its branch moved, so it is unread until I read it, and again with each new commit.
- **With a pull request, it has two heads.**
  The screen shows the one that HQ follows with: what was pushed, or what is here, with the commits that are not pushed among them.
  A change that has only the other head shows that one.
  This revises "a pull request takes over", and "a change has one head".
- **A branch on another machine has no diff here** until the fleet can carry git between machines.

- **What I write is about the head that I look at.**
  When two clients look at the two heads of one change, my [stamps](reviewing.md#stamps) are about the one that a client began to follow last.
  They have no place in the files of the other head, and a stamp that I put there is refused, with a reason of its own, until a client begins to follow that head or only that one is looked at.
  Each stamp keeps which head it was written at, and [only that one settles it](reviewing.md#where-a-thread-sits).
- **A local commit that was amended while it was fetched is no failure.**
  The code stays as it was until the checkout states the commit that took its place.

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

- **A base is the base of the pull request**, and the base that a source states with a branch when there is no pull request: the branch below it in the stack of its workspace, or the branch its workspace was started from.
  Without either, the base of a change is not known.
- **Nothing is stacked on a change whose base is not known.**
  `main` is such a change: every branch of a repository would hang under it otherwise.
- **A stack is made of every change review knows**: the branches that workspaces have, and the heads of the delivered pull requests.
  So a pull request with no workspace of mine is in the stack of the changes around it.
- **The root of a stack is compared with a branch that no change is stacked on.**
  That is the default branch, most of the time.
- **A change has one parent at most**, because it has one base.
- **A pull request from a fork is no parent.**
  Its head branch is in another repository, so no base in this one names it.
  Until [forks](../open-questions.md#pull-requests-from-forks) are decided, it makes no change either, also when its branch has the name of mine.
- **A stack is a tree, not a list.**
  Two changes can be stacked on the same one.
  The children of a change are listed by the number of their pull request, and the ones without one after them, by branch.
- **A cycle is cut.**
  Two changes whose bases name each other would never reach a root.
  The one whose branch sorts first becomes the root.
- **A stack follows what happens.**
  When the change at the root merges, its forge points its children at the branch below, and each child becomes the root of its own stack with the next delivery of the forge.
  When the workspace of a change is gone, the change stays in its stack for as long as it has a pull request.
  When the base of a change becomes another branch, review says `BaseChanged`, so the inbox hangs the stacks again.

A change has a **position** in its stack: `2/4` is the second of four, counted from the root down, each change before its children.
The head of [Changes](hq.md#changes) shows it.

- **A forge that keeps stacks says the position itself.**
  GitHub keeps stacks of pull requests, and says of each pull request which stack it is in, its position there and the size of that stack.
  Review hands that on as it is, with what names the stack on its forge, so a later operation on the stack can address it.
- **Review counts the position where no forge says it**, over the tree of the bases.
  Such a position names no stack of a forge.
- **A change that is stacked on nothing, with nothing stacked on it, has no position.**

## Inbox

The inbox is what a screen is built from: groups of items, and the sources they were learned from.
It maps the changes that review knows, and the workspaces that a source states, to items.
It is generic, and says nothing of where an item comes from.

It is a part of its own, the sans-IO crate `komrade_review_inbox`, which depends on `komrade_review`.
Review cannot depend on it, so the compiler keeps a row out of review.

| Part | Holds |
|---|---|
| A **source** | A name that stays, a title, its kind, and its [status](#the-sources-of-the-inbox). |
| A **group** | A name that stays, a title, and its items. |
| A **row** | A name that stays, a title, badges, what is attached to it, and the rows under it. |
| An **item** | A row of a group, with everything under it: a workspace, its stack and its sessions. It is what the list orders, filters and counts. |
| An **attachment** | Something a row is about: a workspace, a session, a worktree, a branch with its base, a pull request, the position of its branch in its stack. The set is open. |
| A **read state** | How I stand with what is behind a row: `read` or `unread`, with how many things are new when that is known. A row with nothing to read has none. It is a field of the row, and no attachment. |
| A **last activity** | The one moment an item last moved, `changed_at`. An item of which nothing is known has none. |

- **A row needs a name and a title, and nothing else.**
  Every attachment is optional.
- **A source maps its own data into rows**, and states the whole of what it has each time, with the moment that is as of.
  Taking a set twice changes nothing, and an older one is left out.
- **A name stays, and a title may change.**
  A source chooses the name of a row and of a group, and the app keys and compares by it.
  No two rows of the inbox have one name.
- **A row is listed under the row it names as its parent**, and in its group otherwise.
- **The inbox can be built without real data**: a source in memory states rows, and nothing else is needed.
- **The inbox hears review, and review never hears the inbox.**
  Review's server hands the inbox each `ReviewEvent`, in order, before the event goes on the bus.
  An event says that something happened, and the inbox reads the rest through a view of review that only reads: the pull request of a change, its base, its place in its stack, what is unread of each head, and how current each forge is.
- **An attachment is a thing, and a state is no thing.**
  Read and unread, and when an item moved, are fields of the row, beside its name, its title and its attachments.
  An item of a later kind, an issue or an agent's message, brings its own read state from its own domain.

### What the workspaces state

The source of rows is the feature [`workspaces`](workspaces.md#workspace).
A row of the inbox is a [workspace](workspaces.md#workspace): its stack is listed under it, and its sessions too, which the feature `sessions` states.
The host routes what the feature states to review, which follows it as it follows any source of rows.
Today the daemon's own reporter, `CheckoutReporter`, states them, from the tree of that feature.

```text
komrade                                                       a project: a group
  fix-inbox · #131                                            a workspace: an item
      claude · working                                        its sessions, attached and listed under it
      shell                                                   a session with no agent: a terminal
  journal-first-slice · #128                          2/3     a workspace with a stack, on its second branch
      #127 feat(journal): the entry                   1/3     its stack: one change for each branch
      #129 feat(journal): read from a number          3/3
      journal-core · #130                                     a child workspace, dispatched from it
  scratch                                                     a workspace with no pull request and no session
  main · primary                                              the primary workspace of a repository
  #112 fix(feed): a round that never ends                     a pull request with no workspace of mine
gmq
  kafka-4-upgrade                                             a project whose hub does not answer: as of 14:02
```

| A row of a group | Is |
|---|---|
| Its group | The [project](workspaces.md#project) of the workspace. |
| Its folders | The [folders](workspaces.md#folders) of its address, the outermost first: `0.19`. |
| Its title | The name of the workspace in its folder, `authz`: a row says what the lines above it do not say. Under a parent from another folder it starts with its own, `0.20/spike`. |
| Its full title | Its address, `platform/0.19/authz`, for wherever the row stands alone. |
| Attached | Its worktree, its sessions, and the branch it has checked out, with its base. |
| Under another row | When the workspace has a parent workspace, which it was stacked on or dispatched from, and else when a session of another one started a session of it. |
| With each branch, for review | The head commit of the branch, the date of that commit, and where git finds it: the git directory of its clone, and the ref. |

- **One row for a workspace**, however many sessions it has, and also with none.
- **A folder is no row and no item.**
  It is there because an item is in it, so there is none without one.
  It has no read state, no session and no pull request, and each workspace in it is an item by itself.
- **A workspace whose directory [holds its worktrees](workspaces.md#its-layout-on-disk) has a row under it for each repository**, also while it has one, called as the repository, with its worktree, its branch, its pull request and its read state.
  Its own row has its directory and its sessions, and names no branch: a row has one branch and one read state.
  The rows under it list no stack.
- **The row keeps its name when a worktree is adopted**: it is named after the directory, so my selection stays, and the read mark is the change's.
  Where somebody else's checkout is in the directory of a workspace, that one keeps the name and a row of its own.
- **An archived workspace has no row**, and its children are listed where they would be without it.
  Its worktree does not come back as a loose one: with a project, a worktree whose directory is gone has no row.
- **A worktree of a project that is not adopted is listed in the project too**, in its folder, and its row says that it is not adopted.
  One that is inside the directory of a workspace has a row beside it, `main/nested`.
- **A row whose branch was merged names the merged pull request**: its number, its title, the branch it went into and its address.
  It says whether the worktree is at the commit that was merged or at another one, which can hold work that nobody merged.
  Of several, it is the one with the highest number, and the worktree is at a merged commit when any of them was merged there.
  As in the session picker, another pull request of the branch can say more: one that is open, whoever opened it, or one with a higher number that was closed and not merged.
  Then the row names no merged one.
  A pull request from a fork has its branch elsewhere, and counts for nothing here.
  Removing the worktree [asks about work](workspaces.md#removing-a-worktree) all the same.
- **A workspace that is not finished says so in a badge**: `being made`, `being removed` or `not finished`.
- **A workspace has one change for each branch of its stack, in each repository it touches.**
  A change is joined to a workspace by its repository and its branch, as a change is joined to any row.
  A workspace of three repositories names a branch in each, and each is a change of its own, with a stack of its own.
- **A worktree with no branch, or of a clone whose remote names no repository, attaches no branch.**
  It has no change, and nothing to read.
- **It is stated when a workspace changed**, and [while someone looks](#what-wakes-the-rows) also when a branch moved or a session changed.
  Nothing runs by the clock for it.
- **A workspace whose machine does not answer is stated as it last was**, with since when.
- **It says where git finds each branch of a row**: the git directory of its clone, and the ref.
  The machine of the workspace knows both already.
- **One statement is read twice.**
  The inbox's crate reads the branches out of a stated set, each with its base, its head and where git finds it.
  Review's server hands review those branches first, as `BranchesStated`, and then the inbox the rows, with the same moment.
  So no item ever points at a change that review has not heard of, and review hears only branches.
- **The head of a branch is read in the git directory of its clone**: a ref and a commit for each worktree.
  No working tree is read.

Today the daemon's `CheckoutReporter` states the rows: it is told the tree of the workspaces, and reads the sessions and the heads itself.
Every worktree that the tree has is stated from the tree alone, whether it is adopted or not.
A worktree that is in no project is a row as before the projects: in the group of its entry of `[projects.*]`, or of its directory.
The tree has those too, [until `[projects]` leaves](workspaces.md#the-worktrees-in-no-project).
When the daemon starts, its first statement may come before it knows the projects: a row then moves once from the group of its entry of `[projects]` to its project.
It reads what happens in a session from tmux itself, and what happens there wakes nothing.
A session is an attachment of its workspace and no row for now, one in a plain directory is not listed, and the row of a workspace attaches the branch that is checked out alone.

#### What wakes the rows

A commit, a branch that is checked out and a new worktree are made with git, and git tells nobody.
So the machine watches the files that git writes for them, **while someone follows the inbox, and none while nobody does**.

| What I or an agent do | What the machine hears | What follows |
|---|---|---|
| Commit, rebase, or move a branch. | A file of `refs/heads` or `packed-refs` changed in the git directory of the clone. | That clone is read, and no other, and the rows are stated again. |
| Check another branch out. | The `HEAD` of the clone or of the worktree changed. | The same. |
| Make or remove a worktree by hand. | An entry of `worktrees` came or went in the git directory of the clone. | The same, and the workspaces [search](workspaces.md#how-a-worktree-is-found) their projects at once, when git has a worktree that they do not know, or they know one that is gone. |
| Start, rename or end a session. | The daemon did it itself. | The rows are stated again. |
| Open HQ after a while. | Review tells the source of rows that someone looks. | The rows are read again, and the watch begins. |
| Press refresh, or come back to the window of HQ. | Review tells the source of rows to read everything again. | Every head is read, the projects are searched, and the watch is made anew. |

- **The system says that a file changed**: nothing is asked again and again, and no working tree is watched.
- **The watch is there before the branches are read**, so no commit falls between the two.
- **A clone is watched at three places, however many worktrees it has**: its git directory, `refs/heads` in it and `worktrees` in it.
- **A commit costs the read of one clone**, however many there are: its branches, and what its worktrees have checked out.
  What was read of the others is kept.
  A worktree that came or went, and anything that the system lost count of, has every clone read.
- **What changes together is one change**: a rebase is stated once it has been still for half a second, and a long one every five seconds as it goes.
- **A fetch of remote branches wakes nothing**, and neither does `git status`: they write no local branch and no `HEAD`.
- **What komrade writes there itself states nothing twice**: reading writes nothing, and a worktree that it makes or removes is known from its workspace, so it leads to no search, and rows that are the same are not stated again.
- **A watch can fail or miss something**: the system has a limit, loses count, or a disk goes and comes back.
  The log says so where the system does, and when it lost count everything is read again.
  A place that the system would not watch is tried again with the next read of everything.
  macOS gives a service room for the watch of seven clones, so the daemon raises its own limit of open files when it starts.
  Refresh is always a way to the truth: it relies on nothing that was heard.
- **A read that fails is tried again**, ever later and at least every ten seconds, until it works.
  The rows stay as they were meanwhile, and what woke them is not lost.
- **Everything is read again once in ten seconds at most.**
  HQ asks for a refresh each time its window comes to the front, and with a hundred worktrees that can be a second of work.
  A refresh within those ten seconds is carried out when they are over, and several of them are one.
  The watch goes on meanwhile, so a commit shows as soon as ever, and the forges are asked at once.
- **A clone that I make by hand is not heard of**: nobody watches the directories of a project for one, so it shows with a refresh or the next search.
- **Following the inbox does not wake the overview**, on which nothing in it hangs any more.

### What the sessions state

The second source of rows is the feature [`sessions`](sessions.md).
It states the sessions of each machine, each with its place, its name, its agent and its status, and the host routes what it states to the inbox, as it routes the workspaces.

| A session | Is |
|---|---|
| Of a workspace | A row under the row of its workspace, with the session attached: its agent, its model and its status. |
| In the home of a Komrade | Not in the inbox: it is shown with its Komrade. |
| Free | A row apart, under the projects, with the free session attached. |
| The lobby | Nothing. |

- **The inbox works out the [roll-up](sessions.md#status) of a workspace** from the statuses of the sessions listed under its row, and writes it on the item.
  Neither feature can: `workspaces` names no session, and `sessions` reads no workspace.
  Today HQ does it, from the live state of `sessions`.
- **Its moments are the item's**: when a session of the workspace was started, and when something last happened in one.
- **What happens in a session is read from tmux**, by the machine that runs it.
- **It is stated when a session changed**, and once when it is first followed.
- **Review hears nothing of it.**
  A session names no branch, so no change is known because of it.

### What review hangs on a row

- **A row that names a branch gets the pull request of that branch.**
  Its summary says how it concerns me: I opened it, or it asks for my review.
- **A row of a group that names a branch gets its [stack](#stack) under it**: the branches below it, the nearest first, and the ones stacked on it, each under the one it is stacked on.
  The branches of the stack of its own workspace are among them, each with its base, also before any of them is pushed.
  Each is a row with its branch and its pull request attached, called by the title of its pull request, or by its branch.
- **A row that names a branch of a stack gets the [position](#stack) of that branch.**
  It says which rows under an item are below it and which are stacked on it: no badge does.
- **A row that is stated under an item, at any depth, and names a branch of its stack is the row of that branch.**
  So a branch is listed once under an item, and by the name of the workspace that has it.
  Of several rows that name one branch the first is that row, and the others are listed under it.
- **A row that names a branch gets its [read state](#read-state).**
- **An item gets its [last activity](#the-last-activity-of-an-item).**
- **Showing only the items that have a pull request is a filter of the app**, and no part of the data.

Review's [events](../architecture/events.md#the-events-of-review) are about changes, and the inbox writes the items of a change again when it hears one.

When each source last said something, or that a forge cannot be reached, is on [the inbox](#the-sources-of-the-inbox), and on no row.

### A change with no checkout

A pull request that asks for my review, or one of mine with no workspace, is a change that no worktree has.
The inbox gives it an item too.

- **It is listed in the group of the project that holds its repository.**
  When several projects do, it is the first of them, by name, that has a workspace of that repository, and the first by name when none has.
  With no such project, it is in a group named after its repository.
  Today, with no projects, it is the group that holds a worktree of its repository.
- **One that is listed in the stack of an item gets no item of its own.**
  It is listed in that stack, and nowhere else.
- **Of several such changes in one stack, the one nearest to the root gets the item**, and the others are listed under it.
- **Its item is called by the title of its pull request**, and has its branch and its pull request attached, and its stack under it, as any item has.
- **It goes when its change does**, and gives way when a workspace gets its branch: the item of that workspace takes its place.

This revises "a pull request makes no row of a group".
The [time filter](hq.md#display-options) of the app is what keeps a group short: an old pull request is left out.

### Read state

Each row that names a branch says how I stand with its change, as one state.

| On the row | Holds | Means |
|---|---|---|
| `state` | `read` or `unread`. Missing when the row has nothing to read. | How I stand with what is behind the row. The domain of that thing works it out: review for a change. |
| `state`: `read` | Nothing else. | Nothing is new since I read it. |
| `state`: `unread` | With `new` when it is known. | Something is new since I read it, or I never read it. |
| `new` | How many things are new. There only when the row is unread and the number is known. | For a change: the commits since I read it. |

- **The state is worked out against one head.**
  Whoever follows the inbox says which head counts, the pushed one or the local one, and the inbox writes the state of each row for that head.
  A change that has only the other head uses that one.
- **A row knows nothing of heads.**
  The words local and pushed are in the query of the follower, and inside review, where the state is worked out.
  There is never a pair of states on a row.
- **Review works out, and the inbox writes.**
  [Reviewing](reviewing.md#read-mark) says when a head is unread and when its commits can be counted.
- **Unread is never kept.**
  It is worked out again when a head moves, when a head is fetched and when a mark is set.

### The last activity of an item

An item has moments, each from the domain that knows it.
Its last activity is the newest of the ones that count, of the item whole: with its stack and every row under it, so a stack is never torn.
Each moment is when it happened in the world, and never when review heard of it, so a daemon that starts again and hears everything anew moves nothing up.

| Moment | Means | Who knows it | How it travels | Counts |
|---|---|---|---|---|
| A commit here | The branch of a worktree got a commit on this machine. | Git, in the clone. The date is in the commit. | The workspaces state the head with its date, and review says `ChangeMoved`, local, with that date. | Yes. |
| A push, or anything on the pull request | The forge changed the pull request: a push, a comment, a check, a new title. | The forge: `updated_at`. | Review says `ChangeMoved`, pushed, or `PullRequestChanged`, with that moment. | Yes. |
| Something happened in its session | The terminal of a session printed or took a key. | tmux. | The feature `sessions` states it with the row of the session. It is the inbox's own: review knows no session. | Yes. |
| A session started | When a session of the workspace was made. | The store of `sessions`, on the machine of the session. | The feature `sessions` states it with the row of the session. | Yes. A new workspace with no commit yet is on top. |
| I reviewed it | I finished a review. | Review. | `LastVerdictChanged`, and the inbox reads the moment. | Yes. |
| I read it | I opened it, and the app marked it read. | Review: `ChangeRead`. | — | No. The list would move under me while I go through it, and a look at an old item would bring it back. |

- **The inbox writes one moment on the item**, `changed_at`.
  Which moments count is a rule of the inbox, and no setting of the app.
- **An item of which nothing is known has no `changed_at`**: a workspace with no branch and no session.
  It counts as old.
- **The sources and review state moments, and none of them knows what recent is.**
  The app [orders and filters](hq.md#the-inbox-list) by the moment: the back end has no timer, and an item gets old with no event.

### Groups

A group is whatever its source says: a name that stays, and a title.
The workspaces put a workspace in the group of its [project](workspaces.md#project).
It takes the place of the per-machine `[projects.<name>]` of the configuration, which goes.
The inbox knows no factory: which one a project belongs to is said by the feature `fleet`, and [the app](hq.md#the-switch-of-factories) joins the two.
The aliases of a project find its group in a search, as they do in the session picker: that is a matter of [the app](hq.md#the-sidebar).
A group that the inbox makes for the changes of a repository of no project is named after that repository.

The inbox lists the groups by their name, and the items of a group in the order their source stated them, with the items of the changes that no worktree has after them.
That order is the one of the wire, and the app [orders the list](hq.md#the-inbox-list) by last activity.
A group only groups: it says nothing of a source.

### The sources of the inbox

The inbox lists where its data comes from, and how current each source is, so an empty inbox says why it is empty.

| Source | Says |
|---|---|
| A source of rows, as the workspaces or the sessions | Its rows. |
| Each forge, by its host | The pull requests that concern me there. |

A source has a name that stays, `workspaces`, `sessions` or `github.com`, and a title, `Workspaces`, `Sessions` or `GitHub`.
Its kind says whether it is a source of rows or a forge.
A forge knows of no row, so it is never why there is none.

Each source has a **status**:

| Status | Meaning |
|---|---|
| Waiting | The source has said nothing: not in this run, and nothing of it was kept from a run before. |
| Current | What it said last is as of a moment: `GitHub · as of 14:02`. |
| Old | A forge cannot be reached, or refuses. The status says why, and since the first failure after the last answer, and the items keep what was last known. |

- **The status of a forge outlives the run.**
  It is kept with what the forge last delivered, so a run starts with the forge current as of its last delivery, or old since the failure that the run before it saw.
- **The status of a forge is review's**, and review says `ForgeStatusChanged` when it changes, so the inbox writes its list of sources again.
- **A source of rows is current as of the moment its rows were stated for.**
  For the workspaces that is as current as what the hub of each factory last said.
  A project whose hub does not answer keeps its rows as they last were, and says since when.
- **A forge that never answered still says why**: `GitHub · not signed in` stands over an inbox whose items have no pull request.

## Forges

A [forge](fleet.md#forge) is where a repository's pull requests live.
Review is built from what forges know, and it never writes a review to one.

Review speaks to a forge through two contracts, and knows nothing of what is behind them:

| Contract | Review asks a forge |
|---|---|
| `PullRequestFeed` | For the open pull requests that concern me there. See [the feed](#the-feed). |
| `PullRequestContent` | For the forge's part of the [content](reviewing.md#content) of one pull request: its description, its checks and its timeline. Never for a diff. Asked when a change gets its first follower, when its forge says that it is another one while it is followed, by its head, its checks or the moment that it changed, on the first delivery after a question that brought nothing, and on a refresh. |

- **One adapter serves one kind of forge**, and fills the contracts for it.
  GitHub has one now, and Forgejo gets one later.
- **Review routes by host.**
  The content of a pull request is asked at the forge its repository names, and review itself never knows which kind that is.
- **Review's own words are the same for every forge.**
  A pull request and the state of a check mean the same wherever they come from.
  An adapter translates what its forge says into them.
- **Review writes no review to a forge.**
  What I say about a change is [komrade's own](reviewing.md#reviews), and stays there.
- **Merging is the one thing review asks a forge to do**, and only because the forge is where a pull request merges.
  It is a third contract, `PullRequestMerge`, that an adapter may leave out, and nothing else needs it.
  [Merging](#merging) says how.
- **With no forge, no change has a pull request.**
  A forge that cannot be reached leaves what it last said, and every diff that was fetched.

| Forge | Reached through | Its feed |
|---|---|---|
| GitHub | The crate `komrade_github`, and nothing else. | It is asked, when I look: GitHub cannot tell komrade anything. |
| Forgejo | Its own adapter, over Forgejo's API. Later. | It tells: its webhooks reach the daemon on the home network. |

## Merging

I merge the open pull request of a change through its forge.

- **Only I merge.**
  A session is refused, with its token or without, and so is one that asks whether it can be merged.
- **What is merged is what I saw**: the head, the base, the method, the checks and the reviews, which the operation names.
  Review refuses when it knows another head or another base, or when the forge does.
  The forge gets the head with the merge, so that a push in between stops it too.
  GitHub takes no base with it: one that is moved to another base in the moment after the last question is merged there.
- **The forge is asked right before each merge whether it can be merged**, and what stands in the way is a case each:
  it is closed, I may not merge there, it is a draft, it has conflicts, it lacks commits of its base, its base takes merges from a queue alone, a review asks for changes or is missing, a check that has to pass failed or still runs, another rule stops it, or the forge still works that out.
- **komrade merges past no rule.**
  A forge may let me do that as an administrator, by the same request, so what it calls blocked is not sent.
- **A check or a review that no rule asks for stops nothing, when I saw it.**
  How they stand is in the answer to whether it can be merged: a check that failed, still runs or is not there, a review that asks for changes, or that the forge did not say it.
  One that came up after I looked stops the merge all the same, and I may merge again having seen it.
  A check counts by its name with its workflow and what started that, `CI / test (push)`: when one failed that I saw and another one fails after it, that one came up.
  GitHub names 100 checks of a head at most and says how many failed, so of the others the number counts.
- **The method is the one the forge offers me for the repository**, which is in that answer.
  *Assumed*: on GitHub that is the one that I used last there, and else the default of the repository.
- **A merge is sent once, and never dropped halfway.**
  When it takes longer than twenty seconds, it is not known whether it was merged, and komrade says so, and that it may still be sent.
  The merge goes on, also when whoever asked is gone.
- **A pull request has one merge at a time.**
  A second one is refused until the forge is done with the first, also when I was told that it is not known.
- **A refusal does not say that it is not merged**: an earlier merge may still go through.
  So a forge that refused or did not answer is asked once more whether it is merged by now.
  When it still says that it is open, that proves nothing, and what came of the merge stays as it was.
- **When the forge asks to wait, nothing is asked about a merge until that moment**, and whoever asked is told until when.
  Known is what it said to a question about a merge, also to the one after a merge that it refused, and what ended the last round of the feed.
  The feed does not hear of what a question about a merge was told: it asks once, and is told itself.
- **What the forge says otherwise than review knows has the feed ask at once**: another head, another base, or that it is merged or closed, in the answer to whether it can be merged.
- **These questions do not say what they cost.**
  That needs a new kind of question in the [journal](journal.md), which comes with a version of the archive.
- **That it is merged is said by the feed**, as of every other merge: review sets nothing itself, and has the feed ask at once.
- **komrade deletes no branch** and writes no message of its own for the commit.

A stack is merged one pull request at a time, as far as its forge allows that.
GitHub has a newer request that merges a whole stack.
It takes every open pull request below the one it names, at heads that I may not have seen, so komrade does not use it.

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
  Review replaces what it held, works out which changes are known and what moved, builds the stacks again, and says what happened as events.
  The inbox hears them, and its followers are told what changed.
  It also keeps the delivery in the archive, so the next run starts from it.
- **A feed holds its set, and hands it over whole.**
  A delivery that arrives twice, late or out of order changes nothing wrong.
- **A failure has a reason.**
  Review tells four of them apart: I am not signed in to the forge, the program that signs in is not there, the forge asks to wait, or the forge cannot be reached.
  Each one leaves what was known in place, and makes the status of the forge *old*, in [the sources of the inbox](#the-sources-of-the-inbox).
- **Review can ask a forge now.**
  It does so when I ask for a refresh, and when the window of the app comes to the front.
  The sources of rows are [read again](#what-wakes-the-rows) then too.
- **How a feed knows is its adapter's own matter.**
  One is told by its forge, and one has to ask.
  Either way it hands over the whole of its forge, and review cannot tell the two apart.

### GitHub's feed

GitHub can tell only through webhooks, and komrade uses none.
So GitHub's adapter asks, when something says that I look, and never by the clock.

It asks through `komrade_github`, with the login that crate has, and with five GraphQL queries: one for the open pull requests that concern me, one for what was merged, and three for someone who waits: what has a number, its text, and which titles have some words.

| Event | It asks |
|---|---|
| The inbox gets its first follower: HQ opens | Which open pull requests I opened, and which ask for my review. |
| The window of HQ comes to the front | The same. The app sends `refresh` for it. |
| A change gets its first follower: I select its row | The same, unless a round runs: a round brings that pull request with every other one. What was merged is not asked. |
| I press refresh | Everything above, for what is followed. |
| A checkout has a branch that it had not before, while the feed works | What was merged from that branch. |
| Something I do needs to know it, as archiving a workspace does | What was merged from that one branch, at once, also while the feed rests. |
| I type a number, a link or words to [start a workspace](hq.md#the-smart-input) | What has that number, or which open titles have those words, in the repositories of the project, also while the feed rests. |
| An agent starts on a pull request or an issue | Its text, also while the feed rests. |

Asking for the pull requests that concern me is one **round**, and a round ends with one delivery of the whole set.
A round starts with one query, which asks for two lists, and for each pull request on them whole:

| List | Holds |
|---|---|
| Mine | The open pull requests I opened, drafts among them. |
| Asked | The open pull requests that ask for my review by my name, and not through a team I am in. |

- **A pull request arrives whole**: everything its [summary](#pull-request) holds, with how its checks stand, its check runs and its statuses counted together, and its place in the stack GitHub keeps it in, when it is in one.
- **A pull request that is on both lists is mine.**
- **A list longer than 100 is read page after page**, one query for each page, up to `review.pull_request_limit`.
  What I opened is read first.
- **A round reads everything again.**
  The feed holds nothing between two rounds: a pull request that left both lists, or that is not open any more, is not in the next delivery.
- **After its delivery, a round asks what was merged**, unless it runs only because I select a row: from each branch that a checkout has, and that is on neither list.
  A branch is left out once the forge answered for it since the daemon started, a merge is known at the commit its checkout is at, and none of its pull requests is open.
  So one whose merge was kept from before is asked after once, and gets its title then when that was kept without it, unless its forge does not name it any more: review says `MergeDescribed` when it does.
  Once I had a pull request open from it again, it is asked after again.
  One that somebody else opens later from a branch that is left out is not heard of until the daemon starts again, or the checkout is at another commit.
  They are asked by their names, 50 in one query, and the newest ten merged pull requests of each are read, with ten open ones and the newest ten that were closed and not merged, whoever opened them.
  One of a fork, whose branch is only called the same, counts when it was not merged and the branch has none of its own: that is how a pull request of a fork shows that I checked out.
  Of those that were not merged, the newest open one is kept, or else the newest closed one, with its title, its base and its page, also of a branch that nothing was merged from.
  Review says `UnmergedChanged` when that is another one, or stands otherwise.
  So a merge is found that happened while the daemon was off, or before komrade knew the branch.
  A merge that is older than those is not known, and nothing is ever taken for merged that was not found.
  A repository that is not there, or that my login cannot see, has no answer, and the other branches have theirs.
  The default branch of a repository is asked after like any other: `main` can be the head of a pull request too.
  With no such branch there is no such query.
  A feed that rests asks too when something I do needs to know it, after the branches that it is about alone.
  Without an answer the delivery stands, and the next round asks again.
- **Each question says what it cost.**
  Every query also asks GitHub for its own cost and for what is left, which costs nothing itself, and the feed hands that on with why it asked: review says [`ForgeAsked`](../architecture/events.md#the-events-of-review).
  An answer without it is as good as any, and one that is of no use says it all the same.
  A question that never left is not said: nobody is signed in, or there is no connection.
- **When GitHub asks to wait, nothing is asked until that moment**, whichever question it said it to: no next page, no next branches, and no branch that something I do needs.
  A round that still has pages to read is given up, and the branches that are left wait for the next round.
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
  A->>G: what was merged from these branches?
  G-->>A: the newest of each
  A->>R: MergesFound
  Note over Q,G: Nothing is asked while nothing happens.<br/>The inbox says: GitHub · as of 14:02
  Q->>R: refresh: the window came to the front
  R->>A: ask now
  A->>G: the same query
  G-->>A: both lists: pull request 104 has a new head
  A->>R: Delivered, the whole set
  Q->>R: follows the change of pull request 104
  R->>A: look at pull request 104
  A->>G: the same query
  G-->>A: both lists, with pull request 104 as it is now
  A->>R: Delivered, the whole set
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
  Without one, review hears that I am not signed in.
  Without a `gh` on the `PATH` of the daemon, it hears that `gh` is missing, and the app says to install it: GitHub was not asked, so nothing says that it cannot be reached.
  The next event tries again.
- **Nothing is asked while no app is open.**

| Setting | Meaning | Default |
|---|---|---|
| `review.pull_request_limit` | The most open pull requests read of one forge: the ones I opened first, the one that changed last first. | 200 |
| `review.fetch_ahead` | Of how many unread changes, of every forge together, the pushed head is [fetched ahead](reviewing.md#content). With 0 none is. | 10 |

They are set in `[review]` of the global configuration, which the daemon reads when it starts.
The app does not know them.
*Assumed*: `review.fetch_ahead` is set there too, and [not with review's clones](../open-questions.md#where-fetch_ahead-is-set).

Two things can replace this adapter later, behind the same contract, and nothing in review would change: one that asks at an interval while someone looks, and a bot that listens to GitHub's webhooks.

### A forge that is switched off

I switch GitHub off and on in the menu bar item, and the daemon [keeps that](../architecture/fleet.md#where-that-is-kept) over a restart.

- **Review asks a forge that is off nothing at all**, whoever looks: no round, no question about a branch, and no fetch of a head.
- **What it last said stays**, and the inbox says so: `GitHub · switched off, as of 14:02`.
- **A change shows its files when review's clone holds its head already**, and says why it has none otherwise.
- **A refresh reads the worktrees again**, and leaves the forge alone.
- **Whoever needs to know hears at once that it is off**, as when it gives no answer.
  Before `M` removes worktrees the session picker says so and asks me.
  The end of a workspace refuses when only the forge could say that its commits were merged; a merge that review knows of counts.
  A number that I type to [start a workspace](hq.md#the-smart-input) is said as review last knew it, or not to be known here, and words of a title find only what review knows.
  "Ask once" there is the one exception: I have the forge asked for that number, once, and it stays off.
- **Switched on, it is asked at once**, also while the daemon is [idle](../architecture/fleet.md#active-and-idle): one round then, and the daemon stays idle.

### Forgejo's feed

A Forgejo on the home network reaches the daemon, so it tells.
Its adapter comes [later](../plan.md#28-forgejo).

- **The daemon takes its webhooks** on a listener that the home network reaches, checks the signature of each, and hands it to the adapter.
- **The adapter asks once when it starts to work**, and applies each delivery to the set it holds after that.
- **It asks once more when I ask for a refresh, and each time it starts to work.**
  That heals a delivery that was lost while the laptop slept or was elsewhere.
- **A round is many requests, a few at a time**: who I am, the two lists, and for each pull request itself and its checks.
  Its lists hold neither the branches nor the checks of a pull request.
  They have what changed last first, and are read to their end or to `review.pull_request_limit`.
- **Those that ask for my review by my name count, and not through a team**, as on GitHub.
  Its list has both, so each is looked at for my name, and those that ask a team alone take no place of the limit.
  Who gave a review stays among the names that Forgejo has for a pull request.
  When one names me and asks a team too, its reviews say whether it waits for mine.
- **What was merged from a branch is found among the last 100 pull requests of its repository that changed.**
  The oldest Forgejo that is supported cannot be asked for one branch, so a merge that is older is not known.
- **A merged pull request counts at the commit its ref is at**, `refs/pull/104/head`.
  The commit that Forgejo names for it is the tip of its branch, which goes on when somebody pushes to it after the merge.
- **One that was pushed to `refs/for` has no branch**, and counts as one of a fork.
- **Its token needs to read alone**: `read:user`, `read:issue` and `read:repository`.
  It goes to the address that is configured and nowhere else: a redirect is followed below that one alone.
- **A list that changed while it was read is read again**, once.
  When it changes again the round fails, so nothing counts as gone, and checks count as not said.
- **It never asks at an interval.**

## Aggregates

An aggregate is a set of things that change together and are kept together, behind one root.
Everything outside names the root by its identifier, and reaches what is inside only through it.

**A store works on an aggregate root, and on nothing else.**
It loads a whole root and saves a whole root, and no entity or value inside one.
Where its contract has a method for it, it may also note one value of a root that it keeps: the moment of a [known content](#known-content), or the place of a session.
Only [the journal](journal.md#aggregates) and [mail](walkie-talkie.md#aggregates) are kept in parts, because they grow.

### Change

A change is known by its identifier: `ChangeId`, a `Repository` and a `BranchName`.
What review knows of one, its heads, its pull request and its base, is worked out from what the workspaces stated and from the aggregates below, each time, and is kept nowhere.
What is kept under a change is a root of its own: its [marks](reviewing.md#aggregates), and later its reviews.

Invariants of what is worked out:

- A change is known while a worktree of a workspace has its branch, or a forge has an open pull request of it.
- A change has one local head and one pushed head at most.
- The base of a change, when it is known, is another branch than its own.
- The pull request of a change has the change's branch as its head, in the change's repository.
- A change is stacked on one other at most, and on none that is stacked on it.

The stack and the inbox are no aggregates.
They are worked out from what the sources said, and nothing keeps or names them.
Nor is what one source of rows last stated, `StatedRows` in `komrade_review_inbox`: nothing keeps it, because a source states its rows again when it is followed.
It is one set, whole: a newer set replaces everything it held, and a set that is older than the one held changes nothing.

### Known pull requests

What a forge last said about the pull requests that concern me.

| | |
|---|---|
| **Root** | `KnownPullRequests` |
| **Identifier** | A `ForgeHost`: the host of the forge, in lowercase. |
| **Entities** | None. |
| **Value objects** | `PullRequestSummary` for every open pull request, the instant of the delivery, and how the last question ended. `KnownMerges` for each branch that a forge named a pull request of: the merged ones, the one that is open or was closed without a merge, and since when no checkout has the branch. |
| **Store** | `KnownPullRequestsStore`: load every root, save one root, remove one root. |

Invariants:

- It holds one delivery, whole: a delivery replaces every open pull request it held.
- What it holds of the merges of a branch is what every answer named: the last 20 to merge, and each one that a checkout is at. No delivery changes it.
  One that someone asked about is kept with them, but no checkout has to be known at its commit: after 20 newer merges of that branch it may be let go, and offline the answer is then a refusal.
- The merges of a branch go 30 days after the last checkout of it is gone, counted from the first statement without it.
- A pull request number is there once for each repository.
- Every summary is of a repository of this forge.

The instant and how the last question ended are one value, the [status](#the-sources-of-the-inbox) of the forge: current as of the delivery, or old since the first failure after it, with the reason.
Review says to save the root each time a delivery or a failure changes it, and loads every root once when it starts.
A root that was loaded replaces nothing that its forge said in this run, and the root of a host that has no forge on this machine is left out.

### Known content

What a forge last said about one pull request, in full.

| | |
|---|---|
| **Root** | `KnownContent` |
| **Identifier** | The `Repository` and the `PullRequestNumber`. |
| **Entities** | None. |
| **Value objects** | The description, each check, the timeline, the head commit it was read at, and the instant it was read. |
| **Store** | `KnownContentStore`: list which roots are kept and when each was read, load one root, save one root, note that the forge said the same again, remove one root. |

Invariants:

- It belongs to one head commit: content of a newer head replaces it whole.
- Review keeps those of the last `review.keep_content` pull requests, 50 until someone sets it, by when each was read, and those that somebody looks at besides.
  That holds for a pull request that was merged or closed too: it goes once newer ones take its place.
  When the forge says the same again, only the moment changes.
  The moment is the one of the clock, also when that was put back and is earlier than before.
  A root that is not kept, or cannot be read, is no loss: the forge says it again.
- It holds no commit and no patch: both are git's.
  The ID and the title of a commit may be in it, as an entry of the timeline, which is what the forge says of the pull request.
- The checks are those of the head commit it was read at.
  When the change is at another one by now, they are of another commit, and whoever shows them says so.
- A text that is very long is cut, and says so: the page of the forge has all of it.
- The timeline is in the order that the forge gives, the oldest first, and never sorted by time: a commit may carry the time that it was made, and be pushed later.
- What the forge did not name, or I may not read, is counted, and checks that it did not say are never no checks.
- **A check that failed is never hidden by another one of its name**: an older run is left out only when the same check ran again, in a later check suite of the same workflow file.
  Where two of them would read the same, their names say what tells them apart: `CI / test (push)`, `CI / test (pull_request)`.
  The numbers that a [delivery](#the-feed) counts hold the older runs too, so whoever shows the checks counts these, and not the numbers of the row.

## Decided and open

Decided:

- Review knows changes, and no rows.
  A change is known while a worktree of a workspace has its branch, or a forge has an open pull request of it.
- The inbox maps changes and workspaces to items, in a crate of its own, and hears review's events in review's own task.
  A workspace is mapped to an item by its source.
- The inbox is generic: groups of rows, each with a name, a title and whatever is attached to it, and a row needs nothing attached.
  A source maps its own data into rows, and the inbox can be built without real data.
- A row is a workspace, and the inbox groups by project: under each project its workspaces, each with its sessions and its pull requests, and under each its stack.
  A child workspace is listed under its parent.
  The pull requests that concern me, the ones I opened and the ones that ask for my review, are attached, and one with no workspace of mine has an item in the group of its project.
- A change has a local head, a pushed head, or both, so a branch with no pull request can be unread.
- An item has one read state, directly on it, with a count of what is new when that is known, and it names no head.
  Whoever follows the inbox says which head counts.
- An item has one moment of its last activity, and my reading is no activity.
- Things get into the inbox as a stream: a source states the whole of what it has, so each set can be taken twice, and nothing is loaded ad hoc.
- The inbox lists its sources, each with how current it is, and a group only groups.
- An agent is followed through its session, in its workspace, and the draft pull request it opens when it starts.
- Everything reaches review as a stream, and work happens only while someone looks.
- No webhook of GitHub is used, so GitHub is asked: on events alone, and what it said goes stale in between.
- The pull requests that ask for my review are the ones that name me.
- Nothing in review runs by the clock.
- A Forgejo at home tells, through its webhooks.
- A diff comes from git, in a bare clone that review keeps itself for each repository, and works without the internet once its head was fetched.
  Review writes into no clone of mine.
- Review fetches ahead, for a few unread changes.
- A branch with no pull request shows its diff, from the commits that its clone on this machine has.
- The rows come from the features `workspaces` and `sessions`, through the routing of the host, and no reporter of the daemon reads an overview for them.
- The inbox lists the sessions under the row of their workspace, and works out the roll-up of the workspace.
- What a forge last said is kept, and shown as old when the forge cannot be asked.
- Review is generic over forges: GitHub now, Forgejo later, and a repository's forge follows from its remote.
- A stack is built from the bases of pull requests, and from the bases that a workspace states for the branches of its stack where there is none, at any depth.
- No working tree is read: an edit that is not committed is in no diff.
  Review reads commits, in its own clones.

Open, and written here as its recommendation says:

- [Whether the changes below mine are listed.](../open-questions.md#the-changes-below-mine)
  This document lists them under the row they are below, where a forge delivered their pull request.

Open:

- [Pull requests from forks.](../open-questions.md#pull-requests-from-forks)
