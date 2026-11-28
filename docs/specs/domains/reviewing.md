# Reviewing

Reviewing is what happens to one pull request, or one [local change](pull-requests.md#local-change), once I open it.
Review remembers what I read and what I reviewed, fetches what it holds, and works out what is new.

The two are reviewed the same way.
This document says "pull request" for both, and says where a local change differs.

[Pull requests, stacks and the inbox](pull-requests.md) covers what review knows about many pull requests at once.

## Marks

A mark is what review remembers about me and one pull request.
Marks are mine: they belong to a person, not to a machine and not to a session.
They are the only state of review that survives a restart.

| Mark | Remembers | Decides |
|---|---|---|
| **Read mark** | The head commit the pull request had when I last read it. | Whether the inbox shows it as unread. |
| **Reviewed mark** | The head commit at which I last finished a review. | What the diff shows as new. |
| **Viewed mark** | A file I marked as viewed, with the content of its patch at that moment. | Which files are done, and `6 of 14 viewed`. |

### Read mark

A pull request is **unread** when it has no read mark, or when its head commit is another one than its read mark names.

- **Reading sets the mark to the head commit.**
  Opening a pull request reads it, when the [setting](desktop.md#settings) says so.
  Otherwise viewing its last file or finishing a review does.
  The app sends the operation in each case, so the setting stays a matter of the app.
- **I can mark a pull request unread again.**
  That removes its read mark.
- **New commits make it unread, and say how many.**
  The inbox shows `2 new commits` when GitHub can count them from the mark to the head.
  After a force-push that count means nothing, and the inbox shows that the pull request was pushed again.
- **A pull request that is [below](pull-requests.md#inbox) mine is never unread.**
  It is there for context.

Comments of others do not make a pull request unread yet.
They come with [threads](#threads); see [open questions](../open-questions.md#what-makes-a-pull-request-unread).

### Reviewed mark

The reviewed mark is the commit up to which I am done.

- **Finishing a review sets it**, to the head commit I had on the screen.
  Submitting a review on GitHub finishes it, and so does saying that I am done without writing anything.
- **It is review's own.**
  GitHub keeps the commit of a review I submitted, but I cannot approve or request changes on a pull request that my own login opened.
  Most pull requests here are opened by agents under my login, so review keeps the mark itself.
- **Without one, everything is new.**

### Viewed mark

A file is viewed when I said so, with `V`.
The mark keeps a hash of the file's patch at that moment.
A file whose patch changed since is not viewed any more, whatever its name is.

### Marks of a local change

A local change has the same three marks, kept under its checkout and its branch.

- **Its read mark is its head commit**, as for a pull request.
  New commits make it unread.
  Uncommitted changes do not: an agent at work would make it unread every few seconds.
- **Its reviewed mark is the state of its diff**, the hash that its summary carries.
  A commit cannot name what I reviewed when part of it was uncommitted.
  Review keeps the diff I reviewed itself, in a file next to the marks, because nothing else has it.
- **The marks move to the pull request** when one is opened for the branch.
  The read mark carries over as it is.
  The reviewed mark carries over when what I reviewed was a commit with nothing uncommitted on top, and that commit is in the pull request.
  Otherwise the pull request starts with everything new.

### Where marks are kept

Review keeps the marks in one file, `review.toml`, in komrade's data directory.
The diffs it keeps for the reviewed marks of local changes are files in a directory next to it.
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

- **Content comes from where the thing lives.**
  A pull request's content comes from GitHub.
  A local change's content comes from its checkout, through git: its commits since the base and its files with their patches.
  It has no description, no checks, no threads and no timeline, and the overview shows the prompt of its session instead.
  Everything after that point treats the two alike: the diff, what is new, the viewed files.
- **Content belongs to a head commit.**
  Review keeps it under the pull request and that commit, and under the state of the diff for a local change.
  Content of an older commit is of no use for the files and is dropped; threads and checks are asked for again.
- **Content is fetched when a pull request is opened, not with every delivery.**
  It goes through a contract of its own: `PullRequestContent`, which `gh` fills, and [`LocalChanges`](pull-requests.md#local-change), which git fills.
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
  P["Patch<br/>text from GitHub"] --> F["File<br/>path · status · hunks"]
  F --> H["Hunk<br/>a range of old and new lines"]
  H --> L["Line<br/>context · added · removed"]
```

A patch is text in the unified format, and nothing in it says whether GitHub or git wrote it.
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

Review asks GitHub for the diff at the reviewed commit by the commit's ID.
When GitHub no longer has that commit, everything is new, and the strip says so.
For a local change it reads the diff it kept when I finished the review.
See [open questions](../open-questions.md#keeping-the-reviewed-diff).

## Threads

A thread is a conversation on one place of a pull request: a line or a range of lines of a file, or the pull request as a whole.
It holds comments, and it is open or resolved.

A thread belongs to the commit it was written on.
When the lines it names are gone at the head, it is **outdated**: the overview lists it, and the diff does not show it.

Threads are read with the content.
Writing them comes in [a later step](../plan.md#16-inline-threads): a comment on a line, a suggestion, a reply, resolving.

## Draft review

A draft review is what I have written and not sent: comments on lines, a text, and a verdict.

| Verdict | Meaning |
|---|---|
| Comment | I say something, and decide nothing. |
| Approve | The pull request may merge. |
| Request changes | It may not, until the author answers. |

- **A draft is one per pull request.**
- **Finishing a review sends it**, as one review on GitHub, and sets the [reviewed mark](#reviewed-mark).
- **GitHub refuses a verdict on my own pull request.**
  For a pull request that my login opened, the app offers Comment alone.
- **A local change has no verdict.**
  Finishing its review sets the reviewed mark and sends nothing, because there is nothing on GitHub to send it to.
  Its comments are for its session.
- **A draft can go to a session instead.**
  The comments of a draft, with their files and lines, are text that the [session](fleet.md#session) behind the pull request can act on.
  The app asks review for that text, and asks the fleet to send it.

Where a draft is kept until I send it is [open](../open-questions.md#where-a-draft-review-lives).
The draft of a local change is kept by review in any case.

## Decided and open

Decided:

- A pull request opens on its files, the ones changed since my last review first.
- New lines have a yellow edge, also after a force-push.
- Heavy data is fetched when a pull request is opened.
- Without a pull request, the diff comes from the checkout, uncommitted and unpushed work included.

Open, and written here as its recommendation says:

- [Read and unread: kept by review, or taken from GitHub's notifications.](../open-questions.md#where-read-and-unread-come-from)
  This document keeps them in review.

Open:

- [What the first version can do.](../open-questions.md#what-the-first-version-can-do)
- [What makes a pull request unread.](../open-questions.md#what-makes-a-pull-request-unread)
- [Keeping the reviewed diff.](../open-questions.md#keeping-the-reviewed-diff)
- [Where a draft review lives.](../open-questions.md#where-a-draft-review-lives)
- [Whether viewed files go to GitHub.](../open-questions.md#viewed-files-on-github)
