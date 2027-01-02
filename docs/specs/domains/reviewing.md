# Reviewing

Reviewing is what happens to one [change](changes.md#change) once I open it.
Review remembers what I read and what I saw, gets what the change holds, works out what is new, and keeps what I write about it.

It comes in two parts.
Looking at a change comes first: its diff, its overview, and what is new since my last look.
Writing about it comes after: stamps, comments, threads and verdicts, which are komrade's own.

[Changes, stacks and the inbox](changes.md) covers what review knows about many changes at once.

## Marks

A mark is what review remembers about me and one change.
Marks are mine: they belong to a person, not to a machine and not to a session.

| Mark | Remembers | Decides |
|---|---|---|
| **Read mark** | The commit I read the change up to: the head I had on the screen. | Whether each [head](changes.md#heads) of the change is unread, and so whether the inbox shows it as unread. |
| **Seen mark** | The head commit I last looked through, and the commit it was compared with. | What the diff shows as new. |
| **Viewed mark** | A file I marked as viewed, with the content of its patch at that moment. | Which files are done, and `6 of 14 viewed`. |

### Read mark

The read mark is on the change, and names the commit I read up to: the head I had on the screen.
A change has one, or none, whatever heads it has.

A [head](changes.md#heads) of a change is **unread** when it holds commits that the read mark does not, or when the change has no read mark.
Review works that out for the local head and for the pushed head, each by itself, and keeps none of it.

| For one head of a change | It is | The count of new commits |
|---|---|---|
| It holds no commit past my read mark: it is the commit of the mark, or one before it. | Read. | — |
| It holds commits past my read mark, and review's clone has them. | Unread. | Git counts them, from the mark to the head. |
| It is another commit than my read mark, and review's clone does not have it yet. | Unread. | Not known. |
| I never read the change: there is no mark to count from. | Unread. | Not known. |
| The branch was pushed again, or rebased: my read mark is no ancestor of the head. | Unread. | It means nothing, so there is none. That it was pushed again is said where the change is shown, on the stream of the change. |

- **Reading sets the mark to the head I had on the screen.**
  Opening a change reads it, when the [setting](hq.md#settings) says so.
  Otherwise viewing its last file does.
  The app sends `mark-read` in each case, so the setting stays a matter of the app.
  Review saves the marks, and says `ChangeRead`, with the change and that head.
- *Assumed*: **marking a change as [seen](#seen-mark) reads it too**, up to the same head, whatever that setting says.
  I have seen all of it, so no commit of it is new to me.
  The app sends `mark-read` for that as well, once review has the seen mark.
- **Seeing a change never takes the read mark back.**
  The screen can have an earlier head than the one I read up to, as when the new one could not be fetched.
  So that `mark-read` says that the mark only goes forward, and review asks its clone which of the two is later.
  When neither is, as after a rebase, the mark goes to a head that the change has now, and not to one from before.
  So it does when the clone lacks one of the two, unless the mark is at another head that the change has now.
  When the clone cannot be read, the mark stays, and review asks again the next time that I open the change.
- **An undo takes the read mark back only from where it left it.**
  Its `mark-read` or `mark-unread` names that commit, and review leaves a mark that is at another one by then.
- **I can mark a change unread again.**
  `mark-unread` removes its read mark, and review says `ChangeMarkedUnread`.
  Every head of the change is unread again.
- **A head that moves past my mark makes the change unread.**
  That has no event of its own: it is `ChangeMoved`.
  Unread is worked out when a head moves, when a head is fetched, when its commits are counted and when a mark is set, and it is kept nowhere.
- **A branch with no pull request is unread like any other.**
  Its source states its local head, so it is unread until I read it, and again with each commit of an agent.
- **The count needs the commits in review's clone.**
  Review asks its clones for a head that moved: at once when the change is followed, and [ahead](#content) for the unread ones.
  A local head is fetched from the git directory of my clone, with no network.
  When the clone has the head, review says `HeadFetched`, and counts.
  A head with no base is not fetched: it is counted when I read it, review says `HeadCounted`, and that count is kept too.
- **The inbox shows one state for each item.**
  Whoever follows the inbox says which head counts, and each item says `read` or `unread` for that head, with the count when it is known: see [read state](changes.md#read-state).
  An item names no head.
- **The screen shows the head that the dot counted.**
  The app follows a change with the same choice of head, so what I read is what the inbox counted, and one mark is enough.
- **Commits alone make it unread.**
  What others write on a forge does not, and neither does a check that turns red: the row shows that already.
- **Review keeps the mark itself**, and takes nothing from the notifications of a forge.
  It works with no forge, and a forge says nothing of what I did myself: an agent that pushes under my login is me.

### Seen mark

The seen mark is the state up to which I have looked.

- **Saying that I am done sets it**, with `R`, to the state I had on the screen.
  Later, finishing a [review](#reviews) sets it too.
  Review says `ChangeSeen`, with the change, the head and the commit it was compared with.
- **Taking it back removes it**, and review says `ChangeMarkedUnseen`.
- **It names commits: the head I looked at, and the commit it was compared with.**
  A commit can be gone from its forge after a force-push.
  [Review's own clone](changes.md#reviews-own-clone) keeps every head that a mark names under a ref of its own, so "new since my last look" needs no forge, and reads both diffs with git.
- **It keeps no diff.**
  A mark that names a head that its clone lost is as no mark: everything is new.
  A [review](#reviews) must not be lost that way, so a review keeps its diff.
- **A head that review does not hold any more can be marked too**, when its clone has it: undoing sets the mark back to a head from before.
  Review looks for it there first, with no network, and a head that the clone lacks is refused.
- **What I do last with it stays.**
  While the clone is asked, whatever else is asked about the read mark or the seen mark of the change waits, so an answer that comes late never puts an old head in the place of a new one.
- **Without one, everything is new.**

### Viewed mark

A file is viewed when I said so, with `V`.
The mark keeps a hash of the file's patch at that moment.
A file whose patch changed since is not viewed any more, whatever its name is.
Where its lines are, the function that git finds around them and the names git gives to its content are no part of the hash of a text, so a file stays viewed on a newer base for as long as the lines around each change are the same.
So does a file in which a change moved to another place that has the same lines around it.
A file has one mark, whichever head I viewed it at.
So when its patch is another one at the other head, viewing it there takes it off here.
*For later*: a mark for each head.
Of a text that is no UTF-8 those names are a part, as of a picture, because the bytes that the diff lost are in neither.
Review says `FileViewed` when I set it, and `FileMarkedUnviewed` when I take it back.
Setting it names the head that was on the screen and the commit it was compared with: when review holds something else by then, nobody viewed what that has, and it is refused.
A mark of a file whose patch changed since stays until I set it again or take it back.

Each mark has an event for setting it and one for taking it back, in one pattern.
Undo sends the operation that takes a mark back, and an event for one half of a pair would be a trap.

### Where marks are kept

Review keeps the marks in the [archive](#the-archive): one database.
It writes them when a mark changes, in the same step that says the event, and reads them once when it starts.
A store is no listener: a mark that was said and not saved would be wrong after a restart, so saving is review's own duty.
A mark that cannot be saved is set all the same, and holds until the daemon stops or the next mark of that change is saved, since all of them are saved as one.
My [review log](#review-log) is stricter, and says that it was not kept: without a mark I see something once more, and nobody can write my words again.
Marks that are there and cannot be read are left as they are: what I mark in that run is not kept, because a read mark, which opening a change sets, would take the place of all that I have seen and viewed of it.
The commits that a mark names stay in review's clone for as long as the mark does.

The marks of a change go when the change has been gone for `review.keep_marks`, 30 days until someone sets it.

- **A change is gone once review can tell**: no worktree of a workspace has its branch and no forge an open pull request of it, every source of checkouts has looked everywhere, and the forge of the repository has answered in this run.
  Until then nothing is noted and no mark goes, also when its days are over.
  At the start of the daemon the workspaces are found one after the other, and what is not found yet is not gone.
  While its forge cannot be asked or is switched off, the marks stay.
- **The days count from the moment that review could tell.**
  Review notes it with the marks, and takes it away when the change is known again.
  A change that left while no daemon ran is noted in the next run, unless its marks hold an earlier moment.
- **Nothing goes before the forge has answered once more after the days are over**, because a pull request may have been opened again since it last did.
  Where the repository has no forge, the days alone count.
- **My [review log](#review-log) goes by the same rule**, since neither can be had again.
- **Review looks at the time when it handles an input**, and sets no timer for it.

No head and no unread is kept: both are worked out.

## Content

The content of a change is everything about it that the inbox leaves out.

| Part | Holds | Comes from |
|---|---|---|
| **Commits** | Each commit from the base to the head. | Git. |
| **Files** | Each changed file, with its path, its old path when it was renamed, what happened to it, the lines added and removed, and its patch. | Git. |
| **Description** | The text of the pull request. | The forge. Without one, the prompt its workspace was started with. |
| **Opened** | Who opened the pull request, and when. | The forge. |
| **Checks** | Each check, with its name, its state and its page. | The forge. |
| **Timeline** | Pushes, comments and merges on the forge, in the order they happened, and my own reviews among them. | The forge, and komrade. |
| **Threads** | Each [thread](#threads) of my reviews. | komrade. |

- **Git's parts are there once the head was fetched** into [review's own clone](changes.md#reviews-own-clone), and from then on without the internet.
  A [local head](changes.md#heads) is the branch of a worktree, as [the clone on this machine](changes.md#a-branch-with-no-pull-request) has it.
  The forge's parts are there when the forge has been asked, and they say how old they are.
  What the forge said last stays until it says more: while it is asked again, when it does not answer, while it is switched off, and in the next run of the daemon.
  A pull request that I look at is read again when its forge delivers it as another one, also when somebody only wrote a comment, and once for each delivery.
- **Content belongs to a state.**
  Review keeps it under the change and the state of its diff.
  Content of an older state is of no use for the files and is dropped.
- **Content is the live state of a change.**
  The app follows [the change](../architecture/control-plane.md#the-live-state-of-a-change) it has open, and its content arrives on that stream: what review holds at once, and what it reads after.
  The app never asks for content, and never asks again.
- **Content is read while someone has the change open**, and only then.
  Git's parts come through `Clones`, and the forge's through `PullRequestContent`, which the adapter of the forge fills.
  The app shows each part as soon as it is there, and waits for none.
  When the screen closes, review stops reading for that change.
- **Opening is instant when the content is there.**
  Review fetches the heads of unread changes ahead, the one that changed last first, as many as `review.fetch_ahead` says: 10 until someone sets it.
  It is a [setting of the daemon](changes.md#githubs-feed).
  It does so while someone follows the inbox, and also with no app open while the daemon [keeps review current](../architecture/fleet.md#active-and-idle).
- **What is fetched ahead is worked out at each delivery of a forge.**
  Of the unread changes of every forge together, the ones that changed last are due, as many as the setting says: each of them whose pushed head was not fetched yet is.
  One that I read leaves its place to the next one at the next delivery, of whichever forge.
  A forge that is [switched off](changes.md#a-forge-that-is-switched-off) is not fetched from, and its changes take the place of no other.
- **A local head costs no network, and does not count against that number.**
  Each unread one is fetched as soon as its source states it, and at once when someone begins to follow the inbox.
- **What could not be fetched ahead is asked for again after a minute, and then ever longer apart**, up to an hour, whatever is delivered meanwhile.
  Once the head is there, that begins anew.
  When I open the change its head is asked for at once.
- **One head of a repository is fetched ahead at a time**, so a change that I open meanwhile waits for one at most, and for none when its head is there.
- **Fetching ahead reads no diff.**
  The commits are in the clone, and [counted](#read-mark) from the read mark and from the commit of my last verdict.
  The diff is read when I open the change.
- **Review keeps the content of a bounded number of changes**, the ones read last.

What others wrote on a forge is part of its timeline: review shows it, and never answers it there.

## Diff

The diff of a change is its files as hunks of lines.

```mermaid
flowchart LR
  P["Patch<br/>text from git"] --> F["File<br/>path · status · hunks"]
  F --> H["Hunk<br/>a range of old and new lines"]
  H --> L["Line<br/>context · added · removed"]
```

A patch is text in the unified format, as git writes it.
Review parses each patch once, into files, hunks and lines.
The app lays them out: **unified**, as one column, or **split**, as old on the left and new on the right, with a removed line next to the line that replaced it.
Both the parsing and the layout are plain functions over text.

### New since my last look

A line is **new** when it was not part of the change at my [seen mark](#seen-mark).
A file is new when it holds a new line, or when it left the change since.

Review works that out from two diffs: the diff at the seen mark, which it reads in its clone again, and the diff as it is now.
A line that the second adds or removes and the first does not is new.
It compares what the change holds, not the commits in between.
A rebase onto a newer base therefore shows nothing as new, and a force-push by an agent shows only what the agent changed.

- **Lines are compared within one file, and where they stand in it.**
  A line that moved past others is new where it is now, whether the change made those or leaves them alone.
  A line that is there twice now, and was there once, is new once.
  A line whose line end changed is new, and so is a last one that lost its newline.
- **On the same base, the numbers of its lines say where something stands.**
  On a newer one, the lines around it do, above and below, up to the first with a word in it: a brace is everywhere.
  When they are other ones on either side, the line is new, since one line too many is better than one that nobody is shown.
- **A line that is no UTF-8 is there as before only in the same file.**
  Its bytes are lost when the diff is read, so an `é` that became an `è` looks the same, and only the name git gives to the content says that it is not.
- **A file is the one with the same path at my seen mark**, or the one that was made out of the same file of the base when the change gave it another name since.
- **What has no lines can be new too.**
  A file is new, with no new line, when the change gave it another name or mode since, when it deletes what it had only emptied, or when the file is no text and has other content.
  So is one that the change makes out of another file than before, or renames where it was a copy: the other file is gone then, and nothing else says so.
- **A file is never compared for minutes.**
  Its lines that are left when the work is too much count as new: a file of that size was made by a tool.

| The app shows | Meaning |
|---|---|
| **New** | Only the new files, and in them the new lines with a yellow edge. The default. A file with [something of mine that was not sent](hq.md#what-is-new-and-what-i-viewed) is there too. |
| **All** | Every file. New lines keep their yellow edge. |
| `2 of 3 new` | Where I am among the new files. |

The app works out none of this: it is told, with the files, how I stand with them.

| It is told | So it can show |
|---|---|
| The new lines of each file, the added and the removed ones | The yellow edge, on a removed line too |
| That a file is new with no new line | The file under **New**, with what became of it in the place of lines |
| The files that left the change since | Their paths under **New**: they have no diff any more |
| The files that I viewed as they are now | `6 of 14 viewed` |
| That the two diffs are being compared | Every file, with nothing marked as new yet |
| That all of it is new, since I have not seen the change | Every file, and no seen mark to take back |
| That all of it counts as new, since review's clone lost what I saw | The same, with the reason, and a seen mark that can be taken back |

Both diffs are read in review's own clone, so this works with no forge and no network.
It is worked out while someone has the change open: when its files are there, and again when I set my seen mark to another state.
The files are shown before that, and are marked once it is known.

## Reviews

A review is what I say about a change at one moment: comments on lines, a text, and a verdict.

| Verdict | Meaning |
|---|---|
| Comment | I say something, and decide nothing. |
| Approve | The change may merge. |
| Request changes | It may not, until the author answers. |

- **komrade is where reviews live.**
  Every review is kept by komrade, whether the change has a pull request or not.
  No review, no comment and no verdict is ever posted to a forge.
- **A review is made on a state.**
  It names the head commit I had on the screen, and the state of the diff, and it keeps that diff.
- **Agents act on komrade's reviews.**
  A review reaches the [session](sessions.md#session) that wrote the code as a message of the [Walkie Talkie](walkie-talkie.md).
  [Orchestration](orchestration.md) hears each finished review as one event, `ChangeReviewed`, with its verdict, and moves work on what it says.
  A review is quality control for orchestration, and it needs none: it is about a change, and never names a task.
  Nothing reads a forge to learn what I decided.
- **A review needs nothing but komrade.**
  It is written, kept and handed over with no forge and no internet.
- **Finishing a review sets the [seen mark](#seen-mark).**
- **Asking twice finishes one review.**
  A client finishes with a request ID, as it sends with one, and the same one is answered with the review that it made, also after a restart.
  With another verdict, text or commits it is refused.
  So a double click, or another try after a lost answer, makes no second one.
- **I finish on the diff that I had on the screen**, also when the change moved on since.
- **An approval needs no word and no comment.**
  *Assumed*: the two others do, because whoever acts on them needs something to act on.
  Everything counts that I wrote since the review before, also what was sent already.
- *Assumed*: **the text of a review has 4,000 characters at most**, as a comment has.
- **What was not sent goes along as with [`⇧T`](#sending-stamps)**, once the review is kept.
  When the mail refuses it, the review stays finished.
- **A change can have several**, one after the other, as I review it again.
  Its threads carry over from one to the next until they are resolved.
- **My last verdict shows on the row**, with how many commits came after it.
  The inbox hears `LastVerdictChanged` for that, also at a start, and a finished review is [activity](changes.md#the-last-activity-of-an-item) of its item.
- **A review can be read as text**, a finished one and a draft, for whoever is to act on it.
  Each comment stands with the lines and the code that I wrote it on, wherever they are now.
  It says nothing of what was sent or resolved, and names no command.
- **Only a finished review is an event.**
  A draft and a single comment say nothing outside review.

### Draft review

A draft is a review I have not finished.
There is one per change at most.

- **Review keeps a draft like every review**, so it survives a restart of the app and of the daemon.
- **A draft need not be finished.**
  When I only stamp, one draft holds all that I sent, for as long as the change is known.
- **The threads of a draft are placed again** when the code moves before I finish, as [every thread is](#where-a-thread-sits).

### Threads

A thread is a conversation on one place of a change: a part of a line, a line or a range of lines of a file, or the change as a whole.
It holds comments, and it is open or resolved.
A comment can carry a **suggestion**: the lines it would put in place of the ones it is on.

The first comment is mine, and what comes after it is a **reply**: words of mine, or of a session.

- *Assumed*: **an agent's answer is in the thread, under its line, and not also in the mail.**
  One answer is in one place, and each line has its own.
  Until HQ shows threads it is [in the mail](#what-an-agent-does-with-stamps).
  The mail is for what is about no single comment.
- *Assumed*: **an answer resolves nothing.**
  I resolve the thread, or write back, and then it waits for the agent again.
- *Assumed*: **my reply goes with `⇧T`**, [as every comment of mine](#sending-stamps), and not at once.
  I have one reply in a thread at most that was not sent, and another one changes it.
- *Assumed*: **a thread that is resolved takes no reply of mine.**
  I ask for it again instead.
  When an agent resolves it while my reply waits, the reply is sent all the same, and the thread is open again: my words are never lost.
  An agent that resolves it by the number of my reply has read that, and then it stays resolved.
  I do not resolve a thread myself while a reply of mine waits there: I send it or take it off first.
- *Assumed*: **a thread with a reply does not resolve itself.**
  It is a conversation, so only an agent or I end it.
- *Assumed*: **only I write suggestions.**
  An agent changes the code itself.
- *Assumed*: **a suggestion is on whole lines of the file as the change has it**, and not on old lines or on a part of a line.
  It has at least one line and 4,000 characters at most: the stamp Delete takes code out.
- *Assumed*: **a suggestion has no stamp**, and my words beside it when I have some.
  On one place, the last of the two that I give takes the place of the other, and my words stay.
- *Assumed*: **a suggestion never resolves itself**, also when its lines are in the file: the agent resolves it, or I do.
- **A reply is words alone**: no stamp, and no place of its own.
  It has a number as every comment does, and any number of a thread names it.
- **What was never sent takes no reply.**
  I change its words instead.
- **A session replies only where it may [resolve](#what-an-agent-does-with-stamps).**
  What it says twice in a row is there once, so a command whose answer was lost can run again.
- **My reply stands after the answers that came before it was sent.**
  When it goes out or I write it again, and answers came since, it moves below them and has a new number.
- **A thread takes 100 replies at most**, and one has 4,000 characters, as my own words have.
  The answers of sessions on one change have 200,000 characters together, and then a session is told to say the rest in the mail.
  My replies do not count for that, so agents never use up what I can write.
- **On a change that is gone, a session still replies, and I do not**: mine would not be sent.
  One that I wrote before and did not send can be taken off there.
- **The row of a change says how many of its threads wait for me**: a session had the last word there, and they are not resolved.
  The number goes down when I reply or resolve, and not when I look, and it makes nothing unread.
  It is there after a restart too, before anybody looks at the change.
- **Where an agent reads what another one answered, it says that these are no words of mine.**
  It reads the first comment, the last reply before mine and how many are left out.

### Stamps

A stamp is a comment whose words are ready: I press one key, and the agent reads a whole sentence.
It is a comment of my [draft](#draft-review) like any other, on a thread of its own, so it is kept, placed and sent as every comment is.
How I set one is in [HQ](hq.md#stamps).

Tom said that a stamp is a comment of my draft, that stamps are sent together, and that the agent [resolves each](#what-an-agent-does-with-stamps).
He named Delete, Move, Bad and Test with their letters, said what Test asks, and kept Prove it next to Test.
*Assumed*: the letters of Overdone, Rename, Why? and Keep, every other sentence, and with them that Prove it asks for evidence and not for a test.

| Stamp | Asks for | What the agent reads |
|---|---|---|
| **Delete** | A change | Delete this, and what only it needed. Put nothing in its place. |
| **Move** | A change | This does not belong here. Move it to where it fits. If it has to stay, leave it and say why in one sentence. |
| **Bad** | A change | This is not good enough. Find out what is wrong with it, write it again, and say in one sentence what was wrong. |
| **Overdone** | A change | This is more than the task needs. Do the same with less: fewer lines, no extra layer, no case that cannot happen. |
| **Rename** | A change | The name here is wrong or unclear. Choose one that says what it is, and use it everywhere. |
| **Test** | A change | Is this tested? If it is, name the test. If not, write one that fails without it. |
| **Why?** | Words | Why is this here, and why in this way? The reason may stand in the whole message of the commit that brought it (`git blame`, then `git show`), or in what calls it. Answer in a few sentences. Do not change it. |
| **Prove it** | Words | Show that this works. Run it, and say what you ran and what came out. Change nothing. |
| **Keep** | Nothing | This is right. Leave it as it is while you change the rest. |

- **A stamp can have words of mine too**, typed or spoken.
  *Assumed*: on Rename, one word that can be a name is the name I want, and the agent reads "Call it: resync".
- **Words without a stamp are a plain comment.**
- *Assumed*: **a place has one stamp of mine at most that was not sent**, and another one takes its place.
  It is the same comment, so my words stay.
  When the text there is another one than the comment was written on, it is a new comment, and the old one goes.
  The same place is the same file, the same lines and the same columns, so a word and its line can each have one.
  Which one is there goes by the head of now: a stamp that I set right after a push waits until every thread is placed on it.
  One on the head from before the push is refused at once, also while the new files are on their way.
- **A stamp keeps the sentence it had when I set it**, so a sentence that komrade words anew changes none that is there.
- *Assumed*: **on lines that the change took out, Delete is Put back**, and says "Put this back as it was. The change should not have taken it out."
  That is when every line it is on was taken out.
  On old and new lines at once it is Delete, about the lines that are there now, because the old ones are gone already.

A stamp is in one of these states:

| State | Means |
|---|---|
| Not sent | I can change it and take it off. |
| On its way | It is [being sent](#sending-stamps), so it does not change, go off or resolve itself. That usually takes a moment. |
| Sent | The agent has it, so it does not change any more. |
| Resolved | Its agent did what it asks, or I am done with it. It leaves the code. |

- **I resolve a stamp at any moment once it was sent**, as every thread, also when its agent did not.
  So an agent that ended leaves nothing on the code for good.
- *Assumed*: **Delete resolves itself** once it is [gone](#where-a-thread-sits) at the head that it was written at: nothing stands in its place any more.
  On a part of a line that is when nothing is left between what stood before it and after it.
  When its text was only changed, or its place is not clear, it is outdated, and stays.
  So does one in a file that the change made and that is not there now, and I resolve it.
- *Assumed*: **Put back resolves itself** once the change does not take its lines out any more, at the head that it was written at.
- **One that resolves before it was sent goes**, and is not sent.
  No other stamp does, as a new name can be a bad one too: it waits for its agent, or for me.
- *Assumed*: **Keep asks for nothing**, and is resolved once all that it was sent with is.

### Where a thread sits

A thread is anchored to what I saw when I wrote it.

| The anchor holds | Example |
|---|---|
| The file, with the name it has at the base, and the side of the diff | `komrade_control_server/src/stream.rs`, new |
| The lines, of each side that it is on | 46 to 49 |
| The columns, when it is on a part of a line | 9 to 12 |
| The text of those lines, and of the three before and after them | `Err(RecvError::Lagged(_)) => {` … |
| What told this place apart in the file, and how often the lines before it and after it stood there | The text stood once |

The thread holds the head and the base that it was written on, and a hash of its file on each side that it is on, and the anchor does not.
An anchor has a greatest size: 1,000 lines, and 128 KiB of text on each side.
The columns count code points from 1, and a tab is one.
An unchanged line is on both sides, and its anchor names the new one.

The code moves under a thread: an agent commits, amends or rebases.
Review places each thread again on every new head, in the whole file as that head has it, and in the file at the base for old lines.
It reads both in [its own clone](changes.md#reviews-own-clone), and the patch only says which side is which.

1. The file was renamed: the thread follows it.
2. The text stood in the file once, and does so now: the thread is there, also when that is elsewhere.
3. It stood or stands there several times: the thread is at the one place that has the same three lines before it **and** after it.
   Nothing else stood between those lines when the thread was written, whatever its text was, and nothing else does now.
   Where the file started or ended next to it, it has to start or end there.
4. Otherwise the thread is **outdated**.
   The overview lists it with the text it was written on, and the diff does not show it.
5. It is **gone**, and not only outdated, when nothing stands in its place.
   Its text is nowhere in the file, with no other indentation either, and the lines around it stand together, with nothing but blank lines between.
   They did so nowhere when the thread was written, and neither those before it nor those after it stand there more often than then: its own text may have become the same as they are.

**When it is not certain, it is outdated**, so it never jumps to another copy.
A thread that is outdated costs me a look, and one that jumps, or a Delete that resolves itself, costs me code.

- **A line that the diff does not have is not gone.**
  Its thread is in the list, and on the code in [the whole file](changes.md#the-whole-of-one-file).
- **A thread is not placed again while its file stays as it is.**
  That is the file it was written on, and not the one of the last head, so it comes out the same after a restart.
- **Two things cannot be told from the file.**
  A text that stood once, and that went from there while another one like it was written elsewhere: the thread is on that one.
  Code that was moved to another file, or moved and changed at once: it is gone from its place.
- **On old and new lines, the new ones decide.**
  Old lines that are not there any more are left out.
- **A file that is not there any more is gone, unless the change makes another one.**
  It may be split, or moved with so many changes that git calls it deleted and added.
- **A file that the change made, and that is not there now, is outdated and never gone.**
  The diff shows a new file, and cannot say that it had another name before.
- **Nothing is decided while a file cannot be read**, because its commits are on their way or cannot be fetched.
  Every thread in it stays, and it is not known where it is now: nothing takes it out, it resolves nothing, and it is not sent.
  Only a diff that is too large to show [holds up nothing](#sending-stamps), because no wait helps there.
  What I do that needs its place is refused, and says why.
- **A thread is placed in the files of the head that I look at.**
  At what was pushed, threads move once the agent pushed, and at [what is here](changes.md#a-branch-with-no-pull-request) with each commit.
- **A thread keeps which head it was written at**, and only the files of that one say that there is nothing left to do for it.
  A line that only a local commit has is not in what was pushed, and nobody took it out.
  At the other head its thread is placed, and nothing more: it stays in my draft, or open.
- **When both heads are one commit, either decides.**
  A push makes them one, so what I wrote at a local commit is settled in the pushed files as well once the agent pushed its work.
- **When its head is gone, nothing settles it by itself.**
  A worktree that was removed may have had commits that nobody pushed, so such a thread stays until I or an agent resolve it, or I take it off.

An outdated thread is how I see that something was done about a comment.
It stays open until I or an agent resolve it, or until its [stamp](#stamps) does so itself.

A thread on a part of a line needs one more answer when that line is another one now.
The line that took its place is the one that stands between the same lines around it, where no other one did when the thread was written.
A part that was a whole word is found as a whole word alone, so `id` is not in `uuid`.
The first of these that fits decides.

1. What stands before the part and after it is the same, with a letter, a digit or `_` in it: the thread is on what stands between them now.
   Blanks and punctuation stand around anything, so with those alone this rule does not decide.
   When the old text is in there once, it is on that alone.
   So a stamp on a name goes along to the new name.
   When nothing stands between them, the part is gone.
2. The old text is in the line as often as before: the thread is on the same one of them, counted from the left.
   When it is in there once, it is on that one.
3. Otherwise the thread is outdated.
   It goes to no other word, and not to its line.

A thread that starts within one line and ends within another is placed as lines are, and is outdated when one of them changes.

Placing a thread is a plain function over the anchor, the lines of the file and the patch, in the same crate as the diff.

### Handing a review to a session

The comments of a review, with their files, lines and suggestions, are text that the session behind the change can act on.
The app asks review for that text, and sends it as a message of the [Walkie Talkie](walkie-talkie.md) from me, `tom`, to the address of a session of the change's workspace: `claude@komrade/fix-inbox`.
It can do so for a draft and for a finished review.
The [stamps](#sending-stamps) of a draft go before it is finished.

- **The message is kept first, and then delivered as its recipient allows**, as every message of the Walkie Talkie is.
  A session with no agent keeps it until one starts there, and a machine that is off gets it when it is back.
- **A verdict is an event that [orchestration](orchestration.md) hears.**
  Approve completes the task whose worker wrote the change, and request changes dispatches it again, with my review as its brief.
  Review states the verdict, and the routing of the host hands it to orchestration: review names no task and no feature.
- **A change with no task is reviewed all the same.**
  Its verdict is stated, and nothing moves on it.

That is the whole path from what I think to what the agent does, and no forge is on it.

### Sending stamps

I gather stamps, and `⇧T` sends all that were not sent.
The comments of the draft that have no stamp go along.

- *Assumed*: **those are the ones of every change of the workspace**, as with several repositories or a stack, in one message for each change.
- *Assumed*: **it goes to the address of the workspace**, `komrade/fix-inbox`, so its main session gets it, also when that is another one than yesterday.
- *Assumed*: **it is a [note](walkie-talkie.md#types)**, and asks the agent for [no report](#what-an-agent-does-with-stamps).
  It [wakes an agent that is idle](walkie-talkie.md#who-is-woken), because I wrote it.
- **It is text that needs nothing next to it**: each stamp has a number, its name, its file, its lines and columns, the code it is on, its sentence and my words.
- **A part of a line is shown in its line**, with `^` under it.
  That line keeps the tabs of the code.
- **[One message](walkie-talkie.md#limits) has as many as it has room for**, in their order.
  The others wait for the next `⇧T`, and I hear how many those are.
  Nothing goes only when the first one alone is too long.
  A Keep goes along when there is room, takes none from one that asks for something, and is not counted.
- **It tells the agent to read all of it**, because a [check](walkie-talkie.md#limits) prints only the beginning of a long message.
- *Assumed*: **code is shown short**: the first ten lines of a range, and 200 characters of a line, those around the part it is on.
  It says how much is left out.
- **Words that I spoke are marked as spoken**, because a name in them may be spelled wrong.
- **A stamp that is outdated before I send it** is sent all the same, with the text it was on, and says that this is not there any more.
  One that I wrote on what is here, and that is not in what was pushed, says that while the pushed commits are shown.

```
2 stamps on komrade#104, at 4be1c07.
Read all of them before you begin. When a check shows only the start of this message, `read` has all of it.
Do what each of them says, and change nothing else. Skip what is resolved already.
Commit what you change. Then mark each one that you did as resolved, and not before: `komrade stamp resolve --change github.com/acme/komrade:fix-inbox <number>`.
Reply only when there is something to say, once and at the end: what they ask you to say, and which ones you did not do or could not mark, and why. Leave those open that you did not do.
Leave those open too that ask for an answer, as WHY? and PROVE IT do: I read it first.
What follows "I said" was spoken, so a name in it may be spelled wrong.

14. RENAME  komrade_control_server/src/stream.rs, line 47, columns 9 to 12
    |     let data = self.feed.snapshot();
    |         ^^^^
    On: data
    The name here is wrong or unclear. Choose one that says what it is, and use it everywhere.
    Call it: resync

15. WHY?  komrade_control_server/src/stream.rs, lines 60 to 62
    | if self.waiting.len() == self.limit {
    |     return Err(BacklogFull);
    | }
    Why is this here, and why in this way? The reason may stand in the whole message of the commit that brought it (`git blame`, then `git show`), or in what calls it. Answer in a few sentences. Do not change it.
    I said: does anyone ever reach this
```

- **What was sent does not change, and is not sent twice.**
  Finishing the review later hands over only what was not sent yet.
- **Review keeps what is on its way**: the [request](walkie-talkie.md#requests-that-can-be-sent-twice), the text and the address, before anything goes.
  None of the three changes any more, whatever happens to the code or to the draft.
- **The first line of the text is the subject of the message**, and the rest its body.
- **The app carries it in three steps**: it takes the comments from review (`take-comments-to-send`), sends their text to the address with the request, and tells review how that ended (`end-sending`).
  They were sent, in which message, or the mail refused them, and then they count as not sent again.
  A refused one becomes one comment with the one that its place got meanwhile when they are a stamp and words, and both stay when a stamp or words would be lost.
  When one window learned that it was refused and another one sent it after that, it was sent, and does not go again.
- **When the app does not learn how it ended, nothing ended.**
  It quit in between, or the mail says that it may have been sent.
  The comments stay on their way, and the next `⇧T` sends the same again, which makes no second message.
  That needs neither the files nor the pull request, so it can end after that was closed.
  It needs no workspace either: it goes to the address that it was taken for, because only the mail knows whether it went before.
- **What I add meanwhile is not sent yet.**
  `⇧T` first ends what is on its way, and then sends the rest in a message of its own.
- *Assumed*: **Keep by itself is not sent**, because it asks for nothing: it goes along with the others.
- **One comment whose file cannot be read holds up the message of its change**, because nobody knows where it is now.
  The app shows it in [the list](hq.md#the-list-of-stamps), where I can take it off.
  One of a finished review, which I cannot take off, goes all the same: as one whose code is not there any more, with the code that it was written on.
  The other changes of the workspace go all the same.
- **A diff that is too large to show holds up nothing.**
  Nothing has a place in it, however long I wait, so what I wrote goes with the code that it was written on, and says at which commit that was.
  I change it and take it off as before.
- **[The control plane](../architecture/control-plane.md#the-operations-of-review) has the two operations.**
  The ID of a request is the `RequestId` of `komrade_kernel`, so review names no other feature.
- **A change whose workspace is not there has nobody to send to.**
  Its stamps are kept, and the app says why it cannot send them.

### What an agent does with stamps

**It does what a stamp asks, and marks it resolved**, as any review comment, unless the stamp asks for an answer.
I see that in the code, so a stamp has no answer of its own.

- *Assumed*: **"Why?" and "Prove it" ask for words**, so the agent writes those in the mail and leaves the stamp open.
  I resolve it when I have read the answer.
  The sentence that Move, Bad or Test can ask for goes there too.
- *Assumed*: **one that it did not do stays open**, and the mail says why.
- *Assumed*: **all of that is one text**, the reply to that message.
  When there is nothing to say, it sends none: nobody asks an agent for a report.
- *Assumed*: **it resolves with a command**, `komrade stamp resolve`, which the message gives whole.
  It names the change by its repository and its branch, so it needs no pull request.
  When the name of the branch has a character that does not show, the message says so in place of the command, and I resolve what it did: what stood there would name another branch.
  The number is the one that the comment has in the [review log](#review-log), so it stays the same in every message about that change.
  No other comment ever has it, also when the branch went and came back.
  An agent that names one that is not there any more hears that nothing is left to do for it.
- *Assumed*: **a session resolves only what was sent to it or to its workspace**, and what is [on its way](#stamps) there too.
  Any session of the workspace may, so another one can go on with the work.
  The log keeps the address that each comment was sent to.
  A session that was renamed after stamps went to its own address is refused.
  It knows the number, so the message arrived. That ends the sending of this one alone.
- *Assumed*: **the log keeps who resolved a stamp**, and when it was not done I can [open it again](hq.md#the-list-of-stamps).
  That makes a new stamp in my draft, with the same place, kind and words and a number of its own, and the old one stays resolved.
  The text names both: "21. RENAME, again: 14 was resolved, and this is not done."

### The review store

Reviews are the one thing in review that cannot be read again from somewhere else, so they are kept durably from the first comment.

- **Everything I wrote about one change is kept together**, as its [review log](#review-log): its reviews, its threads and their comments.
- **The diff a review was made on is kept too**, as a [kept diff](#kept-diff) that the review names by its state.
- **Nothing in it names a worktree or a machine**, so a review outlives the worktree it was made in.
- **The store is a contract of review, `ReviewStore`.**
  Review says what to keep, and knows nothing of how it is kept.

## The archive

The archive is where komrade keeps what it must not lose.
It was called the workspace (`komrade_workspace`, `workspace.db`), and that word now names the [core unit](workspaces.md#workspace), so [Tom renamed it](../open-questions.md#by-tom-on-2026-12-11): `komrade_archive`, `komrade_archive_sqlite` and `archive.db`, to which a daemon moves `workspace.db` once.
For review that is five kinds of thing, each an [aggregate](#aggregates) behind a store of its own:

| Store | Keeps one root for | The root holds |
|---|---|---|
| `ChangeMarksStore` | Each change I marked | Its read mark, its seen mark, the last review that set that, and its viewed marks. |
| `DiffStore` | Each diff that a review names | The patches, under the state that names them. |
| `KnownPullRequestsStore` | Each forge | Its last delivery: the pull requests that concern me there. And what was merged from the branches that my checkouts have. |
| `KnownContentStore` | Each pull request I opened | What its forge last said of it in full. |
| `ReviewStore` | Each change I wrote about | Its review log. |

- **A store works on a whole root.**
  It loads one, saves one and removes or empties one, and never a part of one.

- **One context defines all the stores.**
  The archive has a context that names every store of every feature: review's five, those of the fleet, the workspaces, the sessions, the Walkie Talkie, the journal and the questions, and those of orchestration and the Komrades as they are built.
  A feature reaches its stores through the context, and never names what is behind one.
  See [the archive context](../architecture/crates/archive.md#the-archive-context).
- **The composition root picks what is behind them.**
  Today that is SQLite: one database file, `archive.db`, in komrade's data directory, through `komrade_archive_sqlite`.
  It does not build on `komrade-store-sqlite`, the old factory's SQLite for issues and counters, which leaves with that factory.
  Orchestration's stores join this context in its place: one database for tasks and reviews, on one machine.
  Tests and `komrade-dev` pick stores in memory.
  Another kind of store is another implementation of the same contracts, and no feature changes.
- **A daemon has one archive.**
  The hub of a factory keeps that factory's state in its own, over all of its projects: its mail, its missions, tasks and dispatches, and, as proposed below, its reviews and marks.

### Where reviews live

Proposed: my reviews and marks live in the archive of the [hub](fleet.md#hub) of the factory of the change.
[Where reviews live](../open-questions.md#where-reviews-live) is open.
They are kept in the archive of the daemon I review on, the one the app talks to.

- **The factory of a change is the factory of the project of its workspace.**
  Its hub is the one writer of what review keeps about it, as it is of the rest of that factory's state.
- **I review from any machine.**
  The app talks to its [home](fleet.md#home) daemon, which passes each operation of review on to the hub of the factory it concerns.
- **A verdict and the task it moves are on one machine.**
  Orchestration of a factory runs on its hub, so a verdict is an event inside that daemon, and crosses no machine.
- **A hub that does not answer shows its reviews as they last were**, with since when.
- **An agent on another machine hears of a review as a message of the Walkie Talkie**, which is handed over until it has arrived.
- **Nothing copies an archive between machines.**

### The move from `workspace.db`

- **A second daemon does not start while another one runs**, one of `v0.1.0` too.
  It stops at `komrade.db`, which every daemon opens first, before it looks at the archive, and says how to take the place of the other: `komrade daemon install`, with the options it had, stops the service and starts this komrade as it, and ctrl-c stops a daemon that was started by hand.
- **The database is copied before it is moved**, as [every archive of an earlier version](#the-version-of-the-archive) is.
  Where no copy can be made, with a full disk for example, `workspace.db` stays where it is.
- **It is locked while it is moved**, so it is safe by itself once `komrade.db` is gone.
- **A move that was cut off is made again or finished by the next start.**
  The log next to the database is copied first, and then the database is renamed, so `workspace.db` is whole until `archive.db` is.
- **A log without its database is set aside, and never removed or joined to another one.**
  A log at `archive.db-wal` with no `archive.db` may be the last of what I had, and nothing says which database it belongs to.
  The daemon moves it to `archive.db-wal.without-database`, warns with that name, and starts.
  It removes such a log only when it is the same, byte for byte, as the one next to `workspace.db`, which is what a cut-off move leaves.
- **A file that cannot be looked at is not one that is not there.**
  When `archive.db` or `workspace.db`, or the log of one, is a link that leads nowhere, as to a disk that is not mounted, the daemon does not start, and changes nothing.

A log that was set aside is put back only next to the very database that it was written for, as that was when they were parted: then I stop the daemon, move what is at `archive.db` and `archive.db-wal` away together, copy the database to `archive.db` and its log to `archive.db-wal`, and start the daemon.
It is not put next to any other database, nor next to one that a daemon has opened since: its pages would be written over those that are there, and break it.
When I do not know which database it belongs to, it stays aside.

### The version of the archive

`archive.db` says which version its tables have, in the `user_version` of SQLite.
An archive with no version, which counts as 0, is what [`v0.1.0`](../plan.md#a0-releases) wrote, or a build before versions.

| Version | What it brought |
|---|---|
| 1 | The tables of review, the fleet and the workspaces. |
| 2 | [The sessions](sessions.md#where-the-records-are), taken over from their files. |
| 3 | [What the daemon was last told to poll](../architecture/fleet.md#where-that-is-kept), taken over from its file. |
| 4 | [How the tabs of each workspace are laid out](workspaces.md#its-tabs-and-panes). |
| 5 | The key that signs [the tokens of the sessions](../architecture/agents.md#who-asks), made by the daemon as it starts. |
| 6 | [Mail](walkie-talkie.md#aggregates): each message, the mailbox of each address, and what the IDs of the messages are made from. |
| 7 | Whose each message and each mailbox is, and not only what they were called. The mail of before did not say it, and the next session with the same name would have read it, so that mail is let go: the copy of version 6 has it. |
| 8 | Who wrote each message in a mailbox, and when each forgotten clone was placed as a workspace. The mail of version 7 is let go in the same way. |
| 9 | Who read a question that was read and has no answer yet. |
| 10 | [The journal](journal.md#retention): each entry, and what tells this journal from every other one. |
| 11 | [The questions](questions.md#what-is-kept), open and over. |
| 12 | Mail without questions and answers. The mail of version 11 is let go, as before, and the journal calls what was sent a note where it was a question, its answer or what closed it. |
| 13 | [What I wrote about each change](#review-log), with since when the change is gone. |
| 14 | Questions that are over can have [another answer](questions.md#another-answer). Nothing that is there changes. |
| 15 | [What I have seen of a change and which files I viewed](#marks-of-a-change), in the document of its marks. No table changed: a build from before would read such a document and write it back without them. |
| 16 | [What a forge last said of a pull request in full](changes.md#known-content), and the word of the journal for the question about it. Nothing that is there changes. |
| 17 | [The diffs that my reviews name](#kept-diff). Nothing that is there changes. |
| 18 | When the first agent ran in [a session](sessions.md#session) and when I named it the main one, in the document of its record, and an entry of the journal for the second. No table changed, for the same reason as 15. |
| 19 | [Finished reviews](#review-log), in the document of a review log, and the number of the last one that set the seen mark, in the document of the marks. And the word of the journal for a verdict. No table changed: a build from before cannot read such a log or entry, and would write the marks back without the number. |
| 20 | [The code that a question is about](questions.md#the-code-it-is-about), in the document of that question. No table changed: a build from before cannot read such a question. Since then what an answer leads to and why one is recommended have several lines too, which needs no version of its own: the form is the same, and a build from before shows them as one line. |
| 21 | [Which message a message replies to](journal.md#kinds), in the entry of the journal for it. No table changed: a build from before cannot read such an entry. What is there does not say it, and that reads as not known. |
| 22 | [The IDs of the questions that I deleted](questions.md#i-delete-a-question). Nothing that is there changes. |

- **A daemon brings an earlier archive up to date in steps, one for each version.**
  A step is one transaction with the version it leads to, so a step that fails, or a daemon that is killed, leaves the version before it, whole.
  A step never changes once a release has it.
- **The archive is for me alone**, because it holds [a key](../architecture/agents.md#who-asks).
  The database, the files that SQLite keeps next to it and every copy have the mode 0600, and one from before that others could read is changed as the daemon starts.
  The mode of a directory stays as it is.
- **The archive is copied before a step changes it.**
  The copy is `backups/archive-schema-<version>.db` in komrade's data directory: one file, which also holds what was only in the log that SQLite keeps next to the database.
  It counts once the archive is locked, and only when nothing wrote to the archive since: another daemon may still run while komrade is upgraded.
  Without a copy nothing is changed, and the daemon does not start, and says why.
- *Assumed*: **there is one copy for each version that an archive was brought from, and komrade removes none.**
  A step that is tried again replaces the copy of its own version, so a daemon that starts over and over does not fill the disk.
  Only a copy that passes the integrity check of the database does: an archive that went bad between two tries leaves the good copy, and the daemon does not start, and says why.
- **An archive of a later komrade is refused, and never touched.**
  The daemon does not start, and says which version it found and which it knows.

To put a copy back:

1. Note the options of the service, `--listen`, `--socket` and `--orchestrator`: the next step removes the file that has them.
   It is `~/Library/LaunchAgents/eu.cruxy.komrade.daemon.plist` on macOS, under `ProgramArguments`, and `~/.config/systemd/user/komrade.service` on Linux, at `ExecStart`.
2. Stop the daemon with `komrade daemon uninstall`, or with ctrl-c where it was started by hand.
   Killing it is not enough: the service starts it again.
   It is gone when `pgrep -fl "komrade daemon"` lists nothing.
3. Move `archive.db` to a name with the date and the time, as `archive-2026-12-28-1430.db`, and `archive.db-wal`, when it is there, to the same name with `-wal` after it, `archive-2026-12-28-1430.db-wal`.
   They hold everything since the copy was made, so they are not removed, and they belong together.
   The log may not stay, or it is read as if it belonged to the copy.
4. Copy `backups/archive-schema-<version>.db` to `archive.db`.
5. Run `komrade daemon install` of a komrade of that version, with the options of step 1.
   It also makes the daemon start at login again, which step 2 ended.
   A later komrade brings the archive up to date again.

For `v0.1.0`, which reads `workspace.db`, step 4 is another: move a `workspace.db` and a `workspace.db-wal` that are there away as in step 3, and copy `backups/archive-schema-0.db` to `workspace.db`.
No `archive.db` may stay then: a later komrade that finds one never looks at `workspace.db`, and what `v0.1.0` wrote would be left out.

### An archive that is damaged

*Assumed*, all of this section.

- **Komrade never empties, replaces or removes a damaged archive by itself.**
  What is in it may still be saved, and only I know what it is worth.
- **A file that is no database keeps the daemon from starting**, and it says which file that is.
  So does damage where [the journal](journal.md#retention) is kept.
  So does damage in the list of its tables, which is on the first pages of the file: from version 17 on it takes more than one.
- **Damage elsewhere is met by whoever reads there**, who hears that the file is damaged.
  The rest of the archive goes on.
- **What is damaged is not asked for again and again.**
  A [wait for mail](walkie-talkie.md#waiting-for-mail) ends and says why, the journal is not tried again, and [a question](questions.md#what-is-kept) only when it changed.
  When an archive is only not available now, each goes on trying.
- **A message that is sent again while the file is damaged is not said to have been sent before.**
  Nobody can know.

The way out is a copy, put back as above, without what came after it.

## Aggregates

The rule for all of them is in [changes](changes.md#aggregates): a store works on an aggregate root, and on nothing inside one.

### Marks of a change

| | |
|---|---|
| **Root** | `ChangeMarks` |
| **Identifier** | The `ChangeId` they are about. |
| **Entities** | None. |
| **Value objects** | The read mark (a `CommitId`), the seen mark (two `CommitId`s: the head, and the commit it was compared with), the number of the last finished review that set the seen mark, the viewed marks (a path and the hash of the file's patch, each), and the moment since which the change is gone, while it is. |
| **Store** | `ChangeMarksStore`: load every root, save one root, remove one root. |

A store is named after the root it keeps, as `KnownPullRequestsStore` is.

Invariants:

- A change has one read mark and one seen mark at most, whatever heads it has.
- It holds no head and no unread: both are worked out from the mark and the heads that the sources and the forges state.
- The number of the last review that set the seen mark stays when I take the mark back, and never goes down.
- A file has one viewed mark at most.
- The commit that a seen mark was compared with is an ancestor of its head, so keeping the head keeps both.

### Kept diff

A diff that a review refers to.
A mark names commits, and keeps none.

| | |
|---|---|
| **Root** | `KeptDiff` |
| **Identifier** | Its `DiffState`: the hash of what it holds. |
| **Entities** | None. |
| **Value objects** | The patches of its files. |
| **Store** | `DiffStore`: list which are kept, load one root, save one root, remove one root. |

Invariants:

- It never changes: another diff has another state, and is another root.
- Its identifier is the hash of its patches, so the same diff is kept once, whoever names it.
- It is dropped when no review names it.
  The review logs say which are named, and the diff itself does not.
  The daemon looks for those as it starts, and one of a review that is being finished counts as named.
  It removes nothing while the logs cannot be listed or one of them cannot be read, because that one may name any diff.
- A diff of more than `review.largest_diff`, 16 MiB until someone sets it, is not kept.
  The review is finished all the same, and says that its diff was too large to keep.
  A diff that review does not hold is measured while it is read, and reading stops at the limit, so the review names the limit and not the size.
  [Review's own clone](changes.md#reviews-own-clone) keeps the head of such a review, as its diff can be read nowhere else.
- Two diffs that differ only in bytes that are no text are two, because each patch names the contents of its file on both sides.
- What is kept is read back only when its patches still have that hash.
  Anything else was damaged, and saving the same diff again mends it.

A diff is a root of its own because it is large and shared.
A review log that held its diffs would write megabytes to add one comment, and two reviews of one state would keep it twice.

### Review log

Everything I wrote about one change.

| | |
|---|---|
| **Root** | `ReviewLog` |
| **Identifier** | The `ChangeId` it is about. |
| **Entities** | `Review`, `Thread`, `Comment` and `Reply`, each identified by its number within the log: `ReviewId`, `ThreadId`, `CommentId`. |
| **Value objects** | `Verdict`, the text of a review and when it was finished, what a review was made on (its head and its base, and a `DiffState`, or the most bytes that were kept when the diff had more), the request that a review was finished with, `Anchor` (file, the lines of each side, the columns of a part, and their text), `Stamp` (which of the nine, and its sentence), `Suggestion`, the text of a comment and whether I spoke it, the message a comment was sent in, the base and the head a thread was written on, which head of the change that was, and a hash of its file, the resolved comment that one asks for again, whether a thread is resolved and by whom, what is on its way (the request, the text, the address and the comments), how the last sending ended (its request, its address and its comments), and when each was written. |
| **Store** | `ReviewStore`: list which logs are kept, with how many threads of each wait for me, which diffs it names, which heads it needs because their diff was too large, the number of its last review, and my last verdict, load one root, save one root, note since when its change is gone, empty one root, whose last numbers stay. |

Invariants:

- A log has one draft at most.
- A finished review does not change: its text, its verdict and its comments stay as they were finished.
  That a comment is sent, and that its thread is resolved and by whom, are no part of that.
  *Assumed*: so what was not sent is neither changed nor taken off any more.
  It is sent all the same, also when its code is gone by then, and says so as [every outdated one](#sending-stamps).
- Every comment belongs to one thread and to one review of this log.
- A thread has at least one comment, and its anchor does not change.
  Where it sits now is worked out, and not kept.
- A review, a thread and a comment keep their numbers, and a number is not used again.
- A comment has a stamp, a text or both, or a suggestion with or without a text, and a reply has a text.
  A thread that was not sent has none, and one reply of mine at most waits to be sent.
- One place has one stamp at most that was not sent.
  There are two when the mail refused one and its place has another one by then, because neither may be lost.
  The one of a finished review and the one of the draft are two as well.
- One request is on its way at most, and it does not change until it ended.
  The one that ended last is not used again.
- A comment that is on its way or was sent does not change.
- A comment that was taken off comes back under its own number, or not at all.
- Every state that a finished review names is a kept diff.
  A review whose diff was too large names none.
  A draft needs none: each anchor holds the text it was written on.

The log is the root, and a single review is not, because the rules reach across reviews: one draft at a time, and threads that carry over from one review to the next.

A log is small, so loading and saving it whole costs nothing that matters.

- **It holds only what I typed, and the few lines each thread is anchored to.**
  The diffs are not in it: a review names its diff by its state, and the diff is a [kept diff](#kept-diff).
- **A busy change has a handful of reviews, some tens of threads and perhaps a hundred comments.**
  With a few hundred bytes for a comment and its anchor, that is tens of kilobytes, and most logs are a few.
- **It is saved at the speed I type.**
  One comment is one save of one small root.
- **A log ends with its change.**
  What I wrote is dropped when the change has been gone for `review.keep_marks`, so no log grows for years.
  Only its last numbers stay, for good: when the branch comes back, an old message to an agent names no new comment.
  Of a log that cannot be read they are lost too.
  Whether it is gone goes by [the rule of the marks](#where-marks-are-kept): only once review can tell.
  It does not hang on them: marking a change unread leaves its log, and the log of a change without marks goes too.
- **A review is finished in one order**: its diff is kept, then its log, then the seen mark, and then `ChangeReviewed` is said.
  When the diff cannot be read or kept, or the log cannot be kept, nothing is finished, and I hear why.
  The [marks of the change](#marks-of-a-change) keep the number of the last review whose seen mark was set, in the same write as that mark.
  So one is still to be set when that number is below the one of the last review in the log: the next start sets it, and says no event again.
  One that I took back does not come back, because its number stays.
  *Assumed*: when a log can be read only later in a run, what I did with the mark in that run counts, and only the number is noted.
  That holds for that run alone: when it ends before the log was read, the next start sets the mark of that review over mine.
- **While a review waits for its diff, what I do on the change waits too**, because it is of the next review.
  What a session says or resolves there does not wait, unless I sent, answered or resolved something before it, which it may be about.
- **What I do is said to be there once it is kept**, and not before.
  When it cannot be kept, nothing is done or taken, and I hear so.
  Only what resolves by itself stays without that, as it does so again after a restart.

It stops being fine when something writes into a log faster than a person does, or when a branch lives for years and collects reviews all that time.
Orchestration that writes its own notes there would be the first.
Agents that answer in threads are held by the [most that their answers on a change have together](#threads), which bounds what a log grows by without me.
The thread then becomes a root of its own, and the log keeps what must stay together: the reviews, and which of them is the draft.
Nothing outside review would notice, because the store is the only thing that changes shape.

## Decided and open

Decided:

- A change opens on its files, the ones changed since my last look first.
- New lines have a yellow edge, also after a force-push.
- The diff is the one of the pull request: what was pushed, read with git.
  A branch with no pull request shows the commits that its clone on this machine has.
- Read marks are kept by review, on the change, and new commits alone make a change unread.
  Unread is worked out for each head of a change, and never kept.
  A branch with no pull request can be unread.
- Each mark has an event for setting it and one for taking it back, and a finished review is one event, `ChangeReviewed`.
- komrade is the source of truth for reviews: every review lives in komrade, anchored to commits, and is never posted to a forge.
- Agents and orchestration act on komrade's reviews, not on a forge's.
- Nine [stamps](#stamps) say the most frequent things with one key: Delete, Move, Bad, Overdone, Rename, Test, Why?, Prove it and Keep.
  They are gathered, and sent together, and the agent does each and resolves it.
- A stamp is on exactly what I selected, also a single word, and otherwise on the line I clicked.
- Reviews are kept durably, in the archive: SQLite for now, behind contracts that one context defines for all stores.
- Looking at changes comes first, and review feedback after it.

Open, and written here as its recommendation says:

- [Where reviews live.](../open-questions.md#where-reviews-live)
  This document keeps them at the hub of the factory of the change.

Open:

- [What is assumed of the stamps.](../open-questions.md#what-is-assumed-of-the-stamps)
- [What others wrote on a forge.](../open-questions.md#what-others-wrote-on-a-forge)
