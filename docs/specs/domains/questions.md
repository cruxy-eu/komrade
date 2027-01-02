# Questions

A question is something that an agent wants of me.
One that it asks in a dialog it does not go on without.
All of them are in one list, which the daemon of their machine makes, and I answer from there without a look for the terminal.

*Built today*: the list, the [decision log](#the-decision-log), `komrade ask`, `komrade questions` and `komrade answer`, and [the hooks](../architecture/agents.md#komrade-hook) that bring the dialog in which Claude Code lets its agent ask to the list, and my answer back into it.
[The Walkie Talkie](walkie-talkie.md) only sends messages, and none of them is a question of this list.

**No question is lost.**
When the daemon does not know whether a question is over, it stays on the list.
That a hook is silent, that a daemon restarted, and that a session cannot be read ends none.

## A question

| Part | What it is |
|---|---|
| **ID** | `q-` and 32 characters, which no other question ever has. Whoever asks makes it: of [the dialog](#the-dialog-of-a-question) that asks, or by chance in `komrade ask`. Asking twice is asking once, and a daemon that restarted gets the same question under the same ID. I am shown its beginning, `q-4k2m9x7a`, and type one of four characters at least, as with a commit in git. |
| **Asker** | The session, the start and the process of its agent, the helper that asks, the prompt that its turn began with, and the order of the moment at which it asked. A free session has no address, and asks too. |
| **Standing** | Whether its agent [stands still](#who-works-on-while-it-asks) until it has the answer, as in a dialog, or works on. |
| **Parts** | 1 to 8, each with a text, a title, what is good to know for it, the answers to choose from with what each leads to, the one that the agent recommends and why, or that it recommends none and why, and whether I pick one or several. |
| **Facts** | What waits for the answer, what happens when I say nothing, and whether what I decide can be undone. Each is there when its agent said it, and is its word alone. A dialog says none of them. |
| **Code** | [The lines that it is about](#the-code-it-is-about), as they were then. It is optional, and a dialog has none. |
| **Asked at** | When it was asked first, as its asker says. A daemon that restarted shows its true age, and the list has the oldest first. |
| **Refs** | What it is about besides its workspace, all of it optional: pull requests, and a ticket. |
| **Answered where** | Here, or in its terminal alone. |

- **A dialog is taken as it comes.**
  A text that is too long is cut, and whoever shows it says so.
  A question that agents write for komrade has limits of its own, at the door of its command.
- **What an agent wrote is Markdown**, and a client that cannot draw it shows its lines as they are.
  An answer, a title and a fact are one line each.
  What an answer leads to and why one is recommended have several where their agent wrote them, as the text and its background have, so each answer can have a sketch of code.
- *Assumed*: **what an answer leads to has at most 4,000 characters, and so has a reason.**
  That is a sketch of some 60 lines, long enough to compare two of them.
  The skill `ask-user` asks for 3 to 15.
- **The preview of a choice in a dialog of Claude Code comes along**, under what the choice says of itself.
  Claude Code draws it as Markdown in letters of one width, so one without a block of code is taken as one, and its columns stay.
- **An answer travels as numbers, as words of my own, or both, for each part.**
  Whoever asked makes labels of the numbers.
- What an agent wrote is cleaned before it is kept, and is only ever shown.
- No log, no event and no `Debug` says what was asked or answered, nor a line of the code.

### What it refers to

- **Its project is that of its workspace**, which the address of its asker names, so it is no ref.
- **The daemon fills in the pull requests** at the moment that the question is asked, and nobody types them: the one of each branch that is checked out in the workspace, as review shows it, merged and closed ones too.
- **Nothing hangs on a ref.**
  A question with none is asked, answered and kept like any other.
  It is on the list at once, and what it refers to follows a moment later, without a look at a forge.
  A free session has no workspace, so its questions refer to nothing.
- **They are values, as they were then.**
  The same question that is asked again keeps its first ones, and they are still there when the workspace is gone.
- **An agent that asks with `komrade ask` may name its ticket**, by the key that its tracker uses, as `SHOP-41` or `#12`.
  It is kept as it was typed, stands next to the pull requests, and is looked up nowhere.
  Nothing in komrade links a workspace to one, so a question of a dialog has none.
- A client shows nothing for a kind that it does not know.

### The code it is about

- **It is 1 to 4 pieces**, each with the lines that follow one another in one file, the number of the first, the path of the file from the root of its repository, and the repository when that has a remote.
- **The lines themselves are part of the question.**
  They are values as [the refs](#what-it-refers-to) are: they stay when the branch moves on, the workspace is gone or the clone is deleted, and the decision log has them until [I delete the question](#i-delete-a-question).
- **Each piece says where its lines were read**: at a commit, which it names, or on the disk, where the file was not as in the last commit.
- **All pieces together have at most 200 lines and 16 KiB** (*Assumed*, as the 4 pieces are).
  More is refused, with how much it may be, and nothing is cut.
- What is cleaned out of a text is cleaned out of a line too, but its tabs and its indent stay, and it stays one line.
  The piece says that its lines were cleaned: the file then has something that I do not see.
- **The same question that is asked again keeps its first lines.**
  A file on the disk may have changed by then, and that makes it no other question.
- Its lines are the word of its agent, as all of it is, and nobody compares them with the repository.
- **The list has the lines of the questions that are open.**
  Of one that is over, the list and a page of the decision log say where its code is and how many lines it has, and [reading that question](#what-the-feature-serves) brings them.
- Who asks names the first line and not the last one, which follows from how many there are.

## The states

| State | Means |
|---|---|
| **Open, here** | I can answer it from the list. |
| **Open, in its terminal** | It asks in its terminal alone: nobody would take an answer from here now. |
| **Answered** | I answered from here, and its agent does not have it yet. |
| **Over** | It ended, with how: answered from here, answered from here [with no agent there to read it](#who-works-on-while-it-asks), in its terminal, its agent went on without an answer, its agent is gone, or its agent went on and nobody said whether I answered in its terminal. |

What I answered and where the question can be answered are two facts, and the list says both.
So one that I answered and whose asker is silent says my answer, and that it asks in its terminal.

These are all the steps:

| What happens | Open, here | Open, in its terminal | Answered | Over |
|---|---|---|---|---|
| The same is asked again | Stays | Open, here. Answered when I had answered before. | Stays | Stays over |
| Its asker waits for the answer | Is told that it is open | Open, here, or answered, as when it is asked again | Is told the answer, once that is [kept](#what-is-kept) | Is told that it is over |
| I answer | Answered | Refused: go to its terminal | Answered with the new one, until its asker was told the one before. Refused after that, until it is over | Refused, with how it ended, unless it [takes the place of my last answer](#another-answer) |
| Its asker is not heard for 45 seconds | Open, in its terminal | Stays | Open, in its terminal, and the list still says my answer | |
| Its [dialog ended](#the-dialog-of-a-question) with an answer | Over: in its terminal | Over: in its terminal, or answered when that is what I had answered | Over: answered when it ended with my answer, and in its terminal otherwise | Said with what, where that was not known |
| Its dialog ended with an answer that cannot be read | Over: in its terminal, and with what is not known | The same | The same | Said so, where not even that was known |
| Its dialog ended with none | Over: went on without an answer | The same | The same | Said so, where that was not known |
| I interrupted its agent while its dialog stood | Over: went on without an answer | The same | The same, until its asker was told my answer. Whether its agent took that is not known then | |
| Its agent went on in another way, and its dialog said nothing | Over: whether I answered is not known | The same | The same | |
| Its agent, or the session, is gone | Over: gone | Over: gone | Over: gone | |
| It is not known what its agent does | Stays | Stays | Stays | |

- **Only `dialog-ended` says that an answer arrived in a dialog.**
  That a hook took it says nothing of what the agent CLI did with it.
- **I can correct an answer that nobody was told.**
  Once its asker was told, it may be in the dialog already, so another one waits until the question is over, and reaches its agent [in another way](#another-answer).
- **45 seconds are of the time that the machine is awake.**
  A machine that slept silenced nobody.
- **An agent of which nothing is known is gone with its terminal.**
  After a power cut nothing is left of what its hooks said, and its session has no terminal.
  While that is there, or tmux cannot say, it stays not known: a daemon that starts again ends no question.
- **That an agent went on is told by what it did since it asked**, and never by what it does now: it may ask something else by then.
  The order of its reports is the one of [the hooks](../architecture/agents.md), so one that comes late counts for the moment at which it was said.
  A helper went on once its turn is over: another tool of it that is through proves nothing.
  Nor does what its agent does: after `Esc` or `/clear` a helper in the background may ask still, so its question stays.
  The hook that says that its turn is over may start late, so one within two seconds after a question proves nothing either.
- **No answer is no decision.**
  Once the time that an agent CLI gives a dialog is over, the dialog ends with no answer, and the list says that its agent went on without one.
  So it is when I leave the dialog with `Esc`.
- **That I did not answer is said only when that is known**: the dialog says so, or I interrupted its agent while the dialog stood.
  Claude Code says nothing of a dialog that I leave with `Esc`, only that I interrupted the agent.
  The dialog stood when the agent itself did nothing between its question and the interrupt.
  The interrupt of a helper says nothing of a question of its agent.
- **When it is only seen that an agent went on, the list says that it is not known whether I answered.**
  I may answer in the terminal while the daemon is away, or too slow to hear it.
- **An end that says more replaces one that says less, and never the other way round**, also after the daemon started again.
  That its agent went on, or is gone, says least, then that nothing was answered, then that something was, and with what is all there is to say.
  So an answer in the terminal that is heard after an interrupt counts.
- One that is over never comes back.
  The daemon knows the last 1,000 and each one whose agent is still to be told a [change](#another-answer), and tells for ten minutes how each ended, also to whoever was away.
- One session has at most 20 open questions.
  One more is not taken, and its agent waits in its terminal all the same: the list has it as one that [stands still](#who-stands-still-in-a-terminal).
  So it is with one that cannot be a question here, such as one with nine parts.

### Who works on while it asks

An agent that asks in a dialog does nothing until that ends, and all the steps above are of such a one.
One that asked with [`komrade ask`](../cli.md#what-agents-ask-me) works on, or ends its turn, and four things are different:

- **Nothing that its agent does ends its question**, because it proves nothing.
  It ends when its agent has my answer, or when its agent is gone, also when the session stays.
  An answer that nobody has by then is first sent to the session as mail, at once, and the question ends as answered.
  When the session has ended too, nobody is left to have it: the question ends as one whose agent is gone, and [the log](#what-is-kept) has my answer.
  When the session is there and no agent of komrade runs in it, the question ends as answered with nobody there to read it, and I am told: HQ says it in a [toast](hq.md#toasts), and the log says it for when I was away.
  The mail stays, for an agent that starts there, and the log goes on saying how it was then.
  An agent that only ended its turn, or that I interrupted, is not gone, and one that was started again is another one, which asks again when it still wants to know.
- **I can answer it from here at any time**, whether somebody waits for the answer or not.
- **It hides nothing in a terminal**: a dialog or a permission of the same agent is in the list next to it.
- One that is too many, or is no question here, is refused, and the command says so: it is in no terminal.
  So is one with a text that is too long, with how long it may be, and nothing of it is cut.

**The answer reaches it once, and in rare cases twice**, printed by its command or as mail:

1. The command waits in the background, prints my answer, and says `took-answer`.
   Only that ends the question as answered: a command that was stopped before it printed the answer has not taken it.
2. When no command took it within 45 seconds after I gave it, or after one last waited for it, komrade sends it to the session as a [note](walkie-talkie.md#types) from me.
   It is sent once [kept](#what-is-kept), repeats the question, and ends it as answered.
   From the moment it is sent, no other answer takes its place, and a command that waits is told that the question is open until the mail has arrived or failed.
   When it cannot be sent, or that is not known, it is tried again after another 45 seconds.
   One that was surely not sent, as to a full mailbox, can be corrected meanwhile.
   When nobody knows it, it may have arrived, so no other answer takes its place, also when a later try finds no mailbox.
   A failure that lasts, such as a full mailbox, keeps the question open until the mail is through or the session has ended.
3. A free session has no mail, so my answer stays on the list until a command waits for it again, or its agent is gone.

- **It is twice the same answer**, and the ID of the question is in both, so its agent sees that.
  It comes twice when the command printed it and could not say so, because it was stopped just then or the daemon was away, and when a command waits while the mail is on its way.
- A command that waits for one that is over and that I answered is told the answer, also when its agent was gone before it had it.
- The command ends when its agent does: it would print the answer to nobody.
- After a restart the 45 seconds begin anew.
- **An agent whose turn is over is woken by the answer.**
  Its command runs in the background, and Claude Code begins a turn when that ends, which was seen after an hour too.
  When no command waits any more, the mail with the answer [wakes it](walkie-talkie.md#who-is-woken).

### Another answer

**What I answered can be changed after its agent went on with it**, also when it asked in a dialog.
The question stays over, and how it ended stays too.

- **My second answer names the one that it takes the place of**, by the moment at which I gave that.
  One that names another than the last is refused, and is told the last one: I may have answered in another window.
  The same answer again changes nothing while its agent has it, and goes out once more when it did not reach it.
- **Whoever asked gets it as mail**, as a [note](walkie-talkie.md#types) from me, once it is [kept](#what-is-kept).
  Its agent may have acted on the first one, so the mail says in its first line that this one takes its place, and has both.
  The one before is the last that reached its agent: when none did, as after it went on without an answer, the mail is that of a first answer, and when nobody knows it, it says so.
- **It is sent until its session has it.**
  When it cannot be sent, or that is not known, it is tried again after 45 seconds, also after a restart.
  Of two in a row the second goes out after the first, because it names it.
  Its request has the moment of the answer in its name, so the mail never takes one change for another.
- **It is refused when it is too long for a message**, with how long it is.
- **It is refused when it would reach nobody**: the session that asked has ended, or has no mail, as a free one.
  When the session ends before it has the mail, the log says that nobody was told.
  When it goes to a session in which no agent of komrade runs, I am told as with a first answer.
- **What cannot be undone takes none**, as its agent said when it asked.
- *Assumed*: **an answer in the terminal cannot be changed from here.**
  It is what the agent says of its dialog, and has no answer from here that another one could name.
- *Assumed*: of a question that is not over there is none yet.
  It ends a moment after its asker was told.
- However long ago the question ended, the daemon reads it from the [decision log](#the-decision-log) and takes one.

### The dialog of a question

**A question is known by its dialog, and never by its text.**
An agent may ask the same words twice, one after the other or both at once, and neither touches the other.

An agent CLI gives each dialog an ID, and the ID of the question is made of the start of the agent and of that ID, so it is the same each time.
A CLI may number its dialogs anew in each start, and they are other questions all the same.

| When | What the agent says |
|---|---|
| Before the dialog opens | `ask`: the question, with its ID. The agent CLI waits for this, for a second at most. |
| The dialog is open | `dialog-opened`: it waits for my answer. The agent CLI does not say here which dialog it is. |
| The dialog ended | `dialog-ended`: with what, and with the ID of the question. |

- **The end of a dialog ends the question with its ID**, and nothing else is looked at.
  Told twice, it ends the same one twice, which does nothing.
  A question whose end never comes stays until its agent went on, also when its dialog never opened.
- **The dialog that is open has the last question that the same speaker asked before it**, by the order of both moments: the same session, start, process and helper, in the same turn.
  When another dialog waits for that one already, when it asks something else, when it is over, or when an earlier one of that speaker has no dialog yet either, the dialog gets none, and is answered in its terminal.
  So the text can only say no, and no answer goes to a dialog that may be another one.
- **A question can be answered here once a dialog waits for it**, and is open in its terminal until then.
- Whoever waits asks its question again, with its ID, when the daemon does not know it: it may have started again before the question was [kept](#what-is-kept), or have been away as the dialog opened.
- **What was asked and answered while no daemon ran is told to the next one as it starts**, by what the hooks left on disk, with when that was.
  It stays there until it is in the [decision log](#the-decision-log), so a daemon that ends before that leaves it to the next one.
  One that runs and was too slow to hear it looks there every 30 seconds.
  What is left may say more of a question that is in the log, and takes nothing from it.
  A question that I left with `Esc` meanwhile is known only until the same agent asks again.
- A question of more than 8 parts or 20 answers, and the 21st open one of a session, is not taken: it is answered in its terminal, and Claude Code asks none of the first two kinds.
- What a dialog ended with is what an agent says for itself.
  It never counts as a decision of mine.
- **An answer goes into the dialog as text**: the answers that I chose in their order, and then my own words, with `, ` between them.
  What the dialog ended with is text too, and may be read in more than one way: my own words may be one of the answers, or begin with one.
  So the hook says every way to read it, and it was my answer when that is one of them.
- **A dialog that asks two things with one text, or gives two answers with one, is answered in its terminal.**
  So is one where I may choose several and an answer has a `, ` in it.
- **What an agent took is said by its dialog alone.**
  When its end got lost, the list says that I answered, and that it is not known whether its agent took that.
  It says that the agent went on without my answer only when I interrupted it before its asker was told.

## Who stands still in a terminal

An agent that waits for me, and of which no question is on the list, is in the list all the same, as "asks in its terminal": with its question, a permission or a login that it needs.
**An agent that has mail and could not be [woken](../architecture/agents.md#how-mail-reaches-an-agent) for it is there too**, until it goes on: I write anything to it, and it has its mail.
It is there once: while a question of it is open that I did not answer, its mail has no row, because my answer begins a turn too.

It is there after three seconds, because its question may be about to come, and each helper has a row of its own.
It stays there while its session cannot be read, and a clock that is set back hides it for no longer than those three seconds.
The dialog of a helper may be on no screen: it can be answered from the list, and its terminal shows nothing.
Where its text is not known, the list says so, and `T` in HQ goes there.

**A permission says what it is for**: the command that the agent wants to run, or the tool that it wants to use and on what, as `Edit(src/lib.rs)`.
What a tool would write is not in it.
A command that asks to run outside the sandbox of its agent begins with `[outside the sandbox]`, since that is more to allow than the command alone.
Who asks for several at once has one row, with the last one that it asked for: nothing says which prompt is on the screen.
A command may hold a secret.
So it is in this list, which no session may follow, and never in the live state of the sessions, in a log, in the journal or in the decision log.
While the permission waits it is also in the [file of its session](../architecture/agents.md#komrade-hook) in the runtime directory.
No other user can open that file, but an agent runs as me and can.

The daemon makes this list, and HQ, the menu bar and the CLI only show it.
It looks while a question is open or somebody follows, and at once when the sessions hear that an agent begins to wait for me or waits no more, or the mail that one goes on which could not be woken.
For what no agent reports, as one that crashed or that began no turn for its mail, it looks again every thirty seconds, and every two while a question of one that stands still is open.
While it is not known of every agent whether it stands still, it looks again after two seconds, and then after twice as long each time, up to thirty: a mailbox may stay damaged.
What an agent reports is looked at at once and makes no pause longer, and when I open the list, the pauses begin anew.
It looks whenever somebody asks for the list: that answer waits for a look that began after it was asked for, for five seconds at most.

**That nobody waits is said only when it is known.**
The list says whether it is known of every agent if it stands still.
When a session cannot be read, or no look was through in time, there may be more than it names.
The mail has a shorter time of its own, so that a slow one hides no permission and no login.
While it does not say of an agent that rests whether it could be woken, a row that says so stays as it was, and the list says that it is not known of every agent.

## How I notice

- **The menu bar item has a number next to its icon**, on macOS: how many agents wait for me.
  It counts what is on the list, with who asks in a terminal, and leaves out what I answered, for as long as its agent can take the answer.
  A line of its menu says of what they are: "2 questions, 1 permission".
  At none there is no number and no line, and neither is there while no daemon answers.
  While it is not known of every agent whether it waits, the line says so.

## What the feature serves

| Operation | By | Does |
|---|---|---|
| `ask` | A session | Puts a question on the list. |
| `wait-for-answer` | The session that asked | Waits 20 seconds at most, and changes nothing. |
| `took-answer` | The session that asked | Says that the answer arrived, which ends the question of one that works on. Said twice it does nothing. |
| `find-question` | A session | Finds the questions that it asked with a command, by the beginning of their ID, also those that are over. One of a dialog is none of them. |
| `dialog-opened` | A session | Says that a dialog of its agent waits for me, and gets the ID of its question. |
| `dialog-ended` | A session | Says what a dialog of its agent ended with. |
| `answer` | Me | Answers, or puts [another answer](#another-answer) in the place of the one that it names, and returns once that is [kept](#what-is-kept) or goes to its agent all the same. It is refused for a session, and for [whoever an agent runs](../architecture/control-plane.md#who-asks), with a token or without one. |
| `read-question` | Me | Reads one question by its whole ID, open or over, however long ago it ended. It is refused as `answer` is. |
| `delete-question` | Me | [Deletes a question](#i-delete-a-question) that is over, by its whole ID, and returns once the archive has nothing of it but its ID. It is refused as `answer` is. |
| `read-log` | Me | Reads 50 questions of the [decision log](#the-decision-log): the last ones, or those that ended before a question that it names. It is refused as `answer` is. |

The live state is the list: the questions that are not over, who stands still in a terminal, how the last ones ended, and whether what is asked and decided now is kept.
It is for me alone, and a session that follows it is refused.

A question is told to other features by its ID and its session: that it was asked, that I answered it, and that it is over.

## What is kept

| What | Kept |
|---|---|
| A question that is open | As soon as it is asked, and with my answer once I gave one. |
| One that is over | In the same place, until [I delete it](#i-delete-a-question): that is the decision log. |
| One that I deleted | Its ID alone, for good. |
| A permission with its command, and that somebody stood still in a terminal | Never. Neither is a question here. |

- **Each has one place under its ID**, from the moment it is asked until long after it is decided.
  So no new question ever writes over an old decision, also when I am shown both as the same.
- **After a restart those that are open are back, with their age.**
  The hook that waits for one waits on, and when it asks again that changes nothing.
  Until it is heard, which is a moment later, the question asks in its terminal.
  One whose agent went on or is gone by then ends as that, and is in the log, which says with what once that is heard.
  Where I had answered, its agent may be at work with that, so no other answer takes its place.
- **An answer is kept before its agent is given it.**
  Otherwise an agent could act on a decision that nobody finds again.
- **It never waits long for that, and nothing else waits at all**, neither whoever asks nor a dialog.
  When the archive fails, or takes longer than two seconds, the answer goes to its agent all the same.
- **That something is not kept is said**: in the live state, by `komrade questions` and `komrade answer`, and in the log of the daemon.
  What was missed is tried again, after a second at first and once a minute at most, and is lost when the daemon stops before that.
  Where the archive [is damaged](reviewing.md#an-archive-that-is-damaged), a question is tried again only when something changed in it, and the others are saved as before.
  What was asked in a dialog and what that ended with is not: it is still on disk, where the hooks left it, for the next daemon.
- **An open one that cannot be read is said in the list**, as "1 question cannot be read by this komrade", until it is asked again.
- One that is [refused](#the-states) for its size, or because its session has too many open, was never on the list and is not kept.
- A daemon that cannot load what is kept does not start: it would ask me again what I answered, and write over it.

### The decision log

It has every question that is over, the one that ended last first, whoever decided it:

| It ended | The log says |
|---|---|
| With my answer from here | What I chose or wrote, and when. |
| In its terminal | "Answered in its terminal", and with what. It never counts as a decision of mine. |
| In its terminal, and with what cannot be read | Just that: answered, and not known with what. |
| With no answer, as its dialog or an interrupt says | That its agent went on without one. |
| Its agent went on, and neither says how | Just that, and that it is not known whether I answered in its terminal. |
| Its agent is gone, and its dialog said nothing | Just that. |

- Each has the question with all its answers and what each leads to, what was answered, when, who asked, the address of that session, which names the workspace, and [what it refers to](#what-it-refers-to).
  Whoever shows a row needs nothing else for it.
- Of one that ended in another way than with my answer, what I had answered from here is in it too.
  When nothing says how its dialog ended, the log says that it is not known whether its agent took that.
- **When I changed my answer, all of them are in it**, in the order in which I gave them, and the last one counts.
  Each change says whether its agent was told, and of the first answer it follows from how the question ended.
- **What is known later is put right**, also when the daemon started again meanwhile: the log then says with what the dialog ended, and when the question ended.
- **A question whose dialog showed more than is kept says so there too**, as one with a text that was cut.
- Order and day are those of the end, as the agent CLI said it, also when the daemon hears it the next day.
- It is no part of the live state, and is asked for in parts.
- One that is kept and cannot be read is said to be there, with why, and hides no other.
- The log hangs on no event: an event may be lost, and says neither the question nor the answer.

### I delete a question

A question may hold what should not stay: a secret in its code, or a name.

- **The whole question goes**: its text, its code, its answers and how it ended.
  Nothing takes out its code alone.
- **I alone do it**, with [`komrade delete-question`](../cli.md), and never a session or whoever an agent runs.
  I am asked once before, as nothing brings it back.
- **One that is open is not deleted**, since its agent waits for the answer.
  One that nobody waits for any more ends by itself, as [its agent is gone](#the-states), and can be deleted then.
- **One that is open and [cannot be read](#what-is-kept) is deleted**, since nobody can answer it.
  An agent that still waits is told that it is over.
- **It leaves every list at once**, also while the archive cannot be written.
  Whoever deleted it is told then that the archive may still have it, and can delete it again to see whether that is over.
  The daemon tries that again for as long as it runs, and where the archive [is damaged](reviewing.md#an-archive-that-is-damaged) only when I delete it again.
  One that stops before that has the question again when it starts.
- **Its ID stays, so the question never comes back.**
  An agent that asks it again is told that it is over, and nothing is put on the list.
- *Assumed*: a change of my answer that its agent was not told yet is not told any more.
- **What went elsewhere stays there**: what an agent was told, as a dialog or as [mail](walkie-talkie.md), and the [copies of the archive](reviewing.md#the-version-of-the-archive) from before a new version.
  So a secret that was in a question has to be replaced in any case, and the command says so before it asks.
- **The bytes can stay for a while on disk.**
  The file of the database may have them until it writes over them.
  Its log, the WAL, is emptied right after the deletion, and has them for longer only when somebody reads at that moment.
  The file that a hook leaves of a dialog has the question until a daemon has read and kept it.

## Aggregates

| Aggregate | Root | Identifier | Holds | Invariants |
|---|---|---|---|---|
| Question | `KeptQuestion` | `QuestionId` | The asker, the parts, what it refers to, what I answered, how it ended, and what I answered after that. | The answer that its asker was told counts, until another one takes its place. Each names the one before. Only what its agent did ends it. One that is over stays over. |
| Questions | `Questions` | One for each daemon | Every open question, the last ones that are over, and the IDs of all that I deleted. | One that was deleted never comes back. |

`QuestionStore` keeps it, in the table `questions` of the archive, and the IDs of those that I deleted in `questions_deleted`.
