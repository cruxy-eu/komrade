# Reviewing

Reviewing is what happens to one pull request, or one [local change](pull-requests.md#local-change), once I open it.
Review remembers what I read and what I reviewed, fetches what it holds, works out what is new, and keeps what I write about it.

The two are reviewed the same way.
This document says "pull request" for both, and says where a local change differs.

[Pull requests, local changes and the inbox](pull-requests.md) covers what review knows about many of them at once.

## Marks

A mark is what review remembers about me and one pull request.
Marks are mine: they belong to a person, not to a machine and not to a session.

| Mark | Remembers | Decides |
|---|---|---|
| **Read mark** | The head commit the pull request had when I last read it. | Whether the inbox shows it as unread. |
| **Reviewed mark** | The head commit at which I last finished a review. | What the diff shows as new. |
| **Viewed mark** | A file I marked as viewed, with the content of its patch at that moment. | Which files are done, and `6 of 14 viewed`. |

### Read mark

A pull request is **unread** when it has no read mark, or when its head commit is another one than its read mark names.

- **Reading sets the mark to the head commit.**
  Opening a pull request reads it, when the [setting](hq.md#settings) says so.
  Otherwise viewing its last file or finishing a review does.
  The app sends the operation in each case, so the setting stays a matter of the app.
- **I can mark a pull request unread again.**
  That removes its read mark.
- **New commits make it unread, and say how many.**
  The inbox shows `2 new commits` when the forge can count them from the mark to the head.
  After a force-push that count means nothing, and the inbox shows that the pull request was pushed again.
- **A pull request that is [below](pull-requests.md#inbox) mine is never unread.**
  It is there for context.

Comments of others do not make a pull request unread yet.
They come with [threads](#threads); see [open questions](../open-questions.md#what-makes-a-pull-request-unread).

### Reviewed mark

The reviewed mark is the commit up to which I am done.

- **Finishing a review sets it**, to the head commit I had on the screen.
  Saying that I am done without writing anything finishes one too.
- **It is review's own.**
  A forge keeps the commit of a review it took, but not every review reaches a forge: a [local review](#local-reviews) never does, and a forge can refuse one.
  GitHub takes no verdict on a pull request that my own login opened, and most pull requests here are opened by agents under my login.
- **Without one, everything is new.**

### Viewed mark

A file is viewed when I said so, with `V`.
The mark keeps a hash of the file's patch at that moment.
A file whose patch changed since is not viewed any more, whatever its name is.

### Marks of a local change

A local change has the same three marks, kept under its repository and its branch.

- **Its read mark is its head commit**, as for a pull request.
  New commits make it unread.
  Uncommitted changes do not: an agent at work would make it unread every few seconds.
- **Its reviewed mark is the state of its diff**, the hash that its summary carries.
  A commit cannot name what I reviewed when part of it was uncommitted.
- **The marks move to the pull request** when one is opened for the branch.
  The read mark carries over as it is.
  The reviewed mark carries over when what I reviewed was a commit with nothing uncommitted on top, and that commit is in the pull request.
  Otherwise the pull request starts with everything new.

### Where marks are kept

Review keeps the marks in one file, `review.toml`, in komrade's data directory.
It writes the file when a mark changes, and reads it once when it starts.
The marks of a pull request go when the pull request has been merged or closed for `review.keep_marks`, 30 days until someone sets it.

The marks are on the machine whose daemon the app talks to.
Another computer with another daemon has its own.

## Content

The content of a pull request is everything about it that a summary leaves out.

| Part | Holds |
|---|---|
| **Description** | The text of the pull request. |
| **Commits** | Each commit from the base to the head. |
| **Files** | Each changed file, with its path, its old path when it was renamed, what happened to it, the lines added and removed, and its patch. |
| **Checks** | Each check, with its name, its state and its page. |
| **Threads** | Each [thread](#threads) of comments. |
| **Timeline** | Reviews, comments, pushes and merges, in the order they happened. |
| **What I may do** | The verdicts and actions the forge allows me on this pull request. |

- **Content comes from where the thing lives.**
  A pull request's content comes from its [forge](pull-requests.md#forges).
  A local change's content comes from its checkout, through git: its commits since the base and its files with their patches.
  It has no description and no checks, and the overview shows the prompt of its session instead.
  Its threads and its timeline are the [local reviews](#local-reviews) that review keeps.
  Everything after that point treats the two alike: the diff, what is new, the viewed files, the threads.
- **Content belongs to a head commit.**
  Review keeps it under the pull request and that commit, and under the state of the diff for a local change.
  Content of an older commit is of no use for the files and is dropped; threads and checks are asked for again.
- **Content is fetched when a pull request is opened, not with every delivery.**
  It goes through a contract of its own: `PullRequestContent`, which the adapter of the forge fills, and [`LocalChanges`](pull-requests.md#local-change), which git fills.
- **Opening is instant when the content is there.**
  Review fetches the content of unread pull requests ahead, the newest first, as many as `review.fetch_ahead` says: 10 until someone sets it.
  It does so only while someone follows its stream.
- **The app asks, and asks again.**
  It asks for the content of the pull request it opens, with one operation.
  When the inbox says that this pull request changed, the app asks again, and review answers from what it holds or fetches what is missing.
- **Review keeps the content of a bounded number of pull requests**, the ones opened last.

## Diff

The diff of a pull request is its files as hunks of lines.

```mermaid
flowchart LR
  P["Patch<br/>text from a forge, or from git"] --> F["File<br/>path · status · hunks"]
  F --> H["Hunk<br/>a range of old and new lines"]
  H --> L["Line<br/>context · added · removed"]
```

A patch is text in the unified format, and nothing in it says whether a forge or git wrote it.
Review parses each patch once, into files, hunks and lines.
The app lays them out: **unified**, as one column, or **split**, as old on the left and new on the right, with a removed line next to the line that replaced it.
Both the parsing and the layout are plain functions over text.

### New since my last review

A line is **new** when it was not part of the pull request at my [reviewed mark](#reviewed-mark).
A file is new when it holds a new line, or when it left the pull request since.

Review works that out from two diffs: the diff of the pull request at the reviewed commit, and its diff at the head.
A line that the second adds or removes and the first does not is new.
It compares what the pull request changes, not the commits in between.
A rebase onto a newer base therefore shows nothing as new, and a force-push by an agent shows only what the agent changed.

| The app shows | Meaning |
|---|---|
| **New** | Only the new files, and in them the new lines with a yellow edge. The default. |
| **All** | Every file. New lines keep their yellow edge. |
| `2 of 3 new` | Where I am among the new files. |

Review asks the forge for the diff at the reviewed commit by the commit's ID.
When the forge no longer has that commit, everything is new, and the strip says so.
For a local change it reads the diff it kept with the [local review](#local-reviews).
See [open questions](../open-questions.md#keeping-the-reviewed-diff).

## Threads

A thread is a conversation on one place of a pull request: a line or a range of lines of a file, or the pull request as a whole.
It holds comments, and it is open or resolved.
A comment can carry a **suggestion**: the lines it would put in place of the ones it is on.

Threads are read with the content.
Writing them is the same for a pull request and a local change: a comment on a line or a range, a suggestion, a reply, resolving.
Where a thread ends up is a matter of [the review](#reviews) it belongs to.

### Where a thread sits

A thread is anchored to what I saw when I wrote it.

| The anchor holds | Example |
|---|---|
| The commit, or the state of the diff, it was written on | `4be1c07…` |
| The file, and the side of the diff | `komrade_control_server/src/stream.rs`, new |
| The lines | 46 to 49 |
| The text of those lines, and of a few lines around them | `Err(RecvError::Lagged(_)) => {` … |

The code moves under a thread: an agent pushes, amends or rebases.
Review places each thread again on every new diff, from the anchor and the diff alone:

1. The lines stand where they stood, with the same text: the thread stays.
2. The same lines stand elsewhere in the file: the thread moves with them.
   When they stand at several places, the lines around them decide, and then the nearest place.
3. The file was renamed: the thread follows it.
4. The lines are changed or gone: the thread is **outdated**.
   The overview lists it with the text it was written on, and the diff does not show it.

An outdated thread is how I see that something was done about a comment.
It stays open until I resolve it.

Placing a thread is a plain function over the anchor and a patch, in the same crate as the diff.
A forge places the threads it holds itself, and its adapter hands review the result.
Review places the threads it keeps: those of a [local review](#local-reviews), and those of a [draft](#draft-review).

## Reviews

A review is what I say about a pull request at one moment: comments on lines, a text, and a verdict.

| Verdict | Meaning |
|---|---|
| Comment | I say something, and decide nothing. |
| Approve | The change may merge. |
| Request changes | It may not, until the author answers. |

- **A review is made on a commit.**
  It names the head commit I had on the screen, or the state of the diff for a local change.
- **Finishing a review sets the [reviewed mark](#reviewed-mark).**
- **Where a finished review goes depends on what it is about.**

| The review is about | It goes | It is then |
|---|---|---|
| A pull request | To the forge of the pull request, as one review. | The forge's. Review reads it back with the content. |
| A local change | Nowhere. Review keeps it. | A [local review](#local-reviews). |

- **A forge can refuse.**
  The adapter says with the content which verdicts the forge allows me, and the app offers those.
  A review that a forge refuses is not finished: it stays a draft, and the app says why.

### Draft review

A draft is a review I have not finished.
There is one per pull request at most.

- **Review keeps a draft itself**, with its threads, until I finish it.
  A draft survives a restart of the app and of the daemon, and it needs no forge to be written.
- **The threads of a draft are placed again** when the head moves before I finish, as [every thread is](#where-a-thread-sits).
- **A draft can go to a session.**
  The comments of a review, with their files, lines and suggestions, are text that the [session](fleet.md#session) behind the pull request can act on.
  The app asks review for that text, and asks the fleet to send it.
  It can do so for a draft and for a finished review.

### Local reviews

A local review is a review of a [local change](pull-requests.md#local-change).
It is a full review: comments on lines, suggestions, threads, replies, resolving, and a verdict.

- **It stays local.**
  Review keeps it, on the machine whose daemon the app talks to.
  It never goes to a forge: not when I finish it, and not later.
- **It is anchored to what I reviewed.**
  It names the head commit of the branch, and the state of the diff when something was uncommitted.
  Review keeps that diff with it, because no commit names it, so "new since my last review" works for a local change too.
- **Its verdict shows on the row.**
  A local change whose last local review requested changes says so, and says how many commits came after it.
- **A branch can have several**, one after the other, as I review it again.
  Its threads carry over from one to the next until I resolve them.
- **It is handed to the session** the same way a draft is: as text, through the fleet.
  That is how the agent hears what I asked for before any pull request exists.

### When a pull request is opened

A branch with local reviews gets a pull request.
The local reviews stay what they are.

- **They do not go to the forge.**
  Nobody but me sees them, and nothing of them appears on the pull request's page.
- **They stay next to the pull request, as its local history.**
  The overview lists them in the timeline, marked as local, among what the forge tells.
- **Their open threads still show in the diff**, marked as local, placed on the pull request's diff as every thread is.
  A comment I made yesterday does not vanish because the agent opened a pull request this morning.
  I can reply to them and resolve them, and that stays local too.
- **What I write from then on is a review of the pull request**, and goes to its forge when I finish it.

### Where reviews are kept

Review keeps what it holds of reviews in a directory, `reviews/`, in komrade's data directory, next to `review.toml`.

| File | Holds |
|---|---|
| One for each branch with local reviews | The local reviews of that branch, with their verdicts, their threads and their anchors, and the diff each one was made on. |
| One for each pull request with a draft | The draft, with its threads and their anchors. It goes when the forge took the review. |

It is more than a mark, so it is not in `review.toml`: a review holds text of any length, and the diffs are large.
A file is named after its repository and its branch, or its pull request, and nothing in it names a machine or a worktree, so a local review outlives the worktree it was made in.

The local reviews of a branch go with its marks: when the branch has had no checkout and no open pull request for `review.keep_marks`.

## Decided and open

Decided:

- A pull request opens on its files, the ones changed since my last review first.
- New lines have a yellow edge, also after a force-push.
- Heavy data is fetched when a pull request is opened.
- Without a pull request, the diff comes from the checkout, uncommitted and unpushed work included.
- A local change is reviewed like a pull request, and that review stays local: it never goes to a forge, also not when a pull request is opened later.
- A review of a pull request goes to its forge.

Open, and written here as its recommendation says:

- [Read and unread: kept by review, or taken from the forge's notifications.](../open-questions.md#where-read-and-unread-come-from)
  This document keeps them in review.

Open:

- [What the first version can do.](../open-questions.md#what-the-first-version-can-do)
- [What makes a pull request unread.](../open-questions.md#what-makes-a-pull-request-unread)
- [Keeping the reviewed diff.](../open-questions.md#keeping-the-reviewed-diff)
- [Whether viewed files go to the forge.](../open-questions.md#viewed-files-on-the-forge)
- [Local threads after a pull request is opened.](../open-questions.md#local-threads-after-a-pull-request-is-opened)
