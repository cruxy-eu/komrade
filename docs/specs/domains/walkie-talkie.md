# The Walkie Talkie

The Walkie Talkie is mail between [addresses](workspaces.md#address): sessions, workspaces, Komrades and me.
A [free session](sessions.md#the-free-session) has no address, so it takes no part in it.
An agent asks another agent a question, a worker reports that it is done, a Komrade asks me to decide, and I answer from HQ.
Every message is kept before anything else happens to it, so nothing is lost when an agent sleeps or a machine is off.

A thread of mail is a [safehouse](#safehouse).

This document says what a message is, where it is kept, and the rules of its delivery.
What of it is built today is in [what is built](#what-is-built).
How a message physically reaches an agent, through its hooks or its terminal, is in [agents, hooks and status](../architecture/agents.md#how-mail-reaches-an-agent).
[Orchestration](orchestration.md) builds on it: a dispatch, a done and an escalation are messages.

## What it is for

- **Agents reach each other without me in between.**
  A worker asks its coordinator, and gets an answer, while I do something else.
- **I reach my agents from one place.**
  What waits for me is in HQ, and my answer goes back from there.
- **It needs no remote control of an agent CLI.**
  Claude Code can message another session on the same machine by itself, and reaches a session on another machine only through its Remote Control, which goes through its vendor's service.
  With the Walkie Talkie I need neither: mail crosses my machines over komrade's own mesh, with no account and no service of anyone else in between.
  So I do not switch Remote Control on to steer a session on the minipc from my laptop: I write to it, and I attach to its terminal from HQ.
- **It is the same for every agent CLI.**
  An address names a session, and not the agent in it, so an agent and a Komrade write to each other the same way.
- **It works without the internet**, between the machines of my fleet.

## Message

A message is one thing that one address says to another.
It never changes once it is sent.

| Field | Meaning | Example |
|---|---|---|
| ID | A `MessageId`, handed out by the side that keeps the sender's mail: the mark of its daemon, six characters that are drawn once, and a number that goes up. Unique in the fleet. | `msg-7f3a9c-813` |
| From | The address that sent it. | `claude@komrade/fix-inbox` |
| To | The address it is for. One address: a message to several is several messages in one safehouse. It is kept in full, and as the sender typed it. | `yuri` |
| Type | What kind of message it is: see [types](#types). | `question` |
| Subject | One line, of 200 characters at most. | `Which base for the stack?` |
| Body | Text of at most 64 KiB, which may be empty. A longer text is a file, and the message names its path. | |
| Safehouse | The [safehouse](#safehouse) it belongs to. | `sh-7f3a9c-809` |
| In reply to | The message it answers, when it answers one. | `msg-7f3a9c-811` |
| Payload | Fields of its type, for the types that carry one. | |
| Request | The ID of the request that sent it, chosen by the sender: see [requests that can be sent twice](#requests-that-can-be-sent-twice). | |
| Sent | When its sender's side kept it. | `2026-12-11 14:02` |

- **The sender is who asked, never what the message says.**
  The control plane knows [who asks](../architecture/agents.md#who-asks), and a session can only send as its own address.
- **A text is cleaned when it is sent.**
  Control characters but line breaks and tabs are dropped, and so are those that turn the direction of writing around, so nothing that is kept can move a cursor or colour a terminal.
  Characters that show as nothing and that a model reads are dropped too, so nobody hides an order from me in a message that an agent gets.
  A braille blank in the body of a message becomes a space, so a chart keeps its columns.
- **What a message says is in no log**, in no error and in no event.
- **A message names no machine.**
  An address names no machine, and neither does anything a message holds.
- **A message holds text and fields, never files.**
  A file is named by its path in a workspace, or a report is a path the payload names.

### Types

komrade has seven types of message.

| Type | Says | Payload | Wakes the recipient |
|---|---|---|---|
| `note` | Something the recipient should know. | None. | No, unless the recipient is a sleeping Komrade with a trigger on mail. |
| `question` | Something the sender needs answered before it goes on. | The task and the dispatch it is about, when it is about one. | Yes. |
| `taken-back` | Its sender needs no answer to their question any more. | None: `in reply to` names the question, and the body is why, when they say it. | No. |
| `went-on` | Its sender went on without an answer to their question. | The number of the answer that it took, when it is one that the question gives, which [my mailbox](#the-live-state) alone says. `in reply to` names the question, and the body is with what. | No. |
| `answer` | The answer to a question or to an escalation. | None: `in reply to` names what it answers. | Yes. |
| `done` | A worker finished its dispatch. | The task, the dispatch, the outcome (`succeeded` or `failed`), the files it changed and the path of a report, when it wrote one. | Yes. |
| `escalation` | Something is wrong, and the recipient must act. | The task and the dispatch, when it is about one, and the stop reason when komrade sent it. | Yes. |

- **A note does not wake an agent.**
  It is delivered the next time the agent is handed its mail, which a question, an answer or the end of its turn brings.
- **`done` is for [orchestration](orchestration.md).**
  It is sent once, by a worker, about its own dispatch.
- **Any session may send an `escalation`**, to whoever can act, when its work stands still until they do.
  komrade itself sends an `escalation` when a worker's turn ended with no report: see [supervision](orchestration.md#supervision).
- **A type has no priority.**
  A question already wakes, and an escalation already waits for someone to act.

A status, a dispatch, a handoff, a gate and a heartbeat are no types of message.
A dispatch and a gate are things of [orchestration](orchestration.md), with their own operations.
A status is what [hooks report](../architecture/agents.md#status), and nobody sends one.
There is no heartbeat, because silence never proves anything: see [supervision](orchestration.md#supervision).

## Mailbox

A mailbox holds the mail of one holder, a session, a workspace or me: what they received, and whether each message was read.
Each has one, and an address is what they are called now.

| Address | Its mailbox lives on | Written by |
|---|---|---|
| A session, `claude@komrade/fix-inbox` | The [hub](fleet.md#hub) of the factory of its project, `komrade`. | That hub's daemon. |
| A workspace, `komrade/fix-inbox` | The same. | That hub's daemon. |
| A Komrade, `yuri` | Its [home machine](komrades.md#komrade). | That machine's daemon. |
| Me, `tom` | Each hub and each Komrade's home, for the mail that was sent to me from there. | The daemon of each. |

- **A session's mailbox is not on the machine that runs it.**
  The hub keeps it, so mail to a session waits while its machine is off.
  The hub hands a message to the machine of the session when it is time to [deliver it](#delivery).
- **My mailbox is the sum of its parts.**
  Each hub and each home keeps what was sent to me from there, and HQ follows every one of them.
  "What waits for me" is their merge: see [questions](#a-question-and-its-answer).
- **A mailbox belongs to its session, and not to the address of it.**
  A session that is renamed keeps its mail, its safehouses and the questions that wait for it.
  The next session with that name has none of it: it neither checks, lists nor reads what the one before sent or received.
- **Mail to a name that nobody has now is refused**, also when a session had it and was renamed.
  Who had a name last is not kept, and another session may have had it since, so the refusal names the sessions that are there.
- **A mailbox outlives the session it belongs to.**
  What a session that ended did not read stays kept, and I alone see it, with `komrade radio list --address`.
  No session gets it, also not one of the same name.
  What an [address](workspaces.md#address) reaches when it no longer exists is the workspaces' matter.
- **A session with no agent keeps its mail.**
  The mail waits until an agent starts there, and comes with its first prompt.
  Nothing is ever typed into my own shell.

### The mail of a workspace

- **Its [main session](sessions.md#session) reads it**, with its own mail, in one `check`, and answers it as itself.
  Nobody else in the workspace does.
- **It waits while no main session is known there**, and the first one gets it.
  A `check` of any other session in the workspace says how much waits for that, and hands none of it over.
- **When another session becomes the main one, that one reads it from then on.**
  What the one before read does not come again, but for the questions that it leaves open.
  It no longer lists or reads the safehouses of the workspace, but for those that it wrote in.
- **A question that a main session read and left open goes to the next one**, whether the one before ended or was replaced.
  Whoever is not the main session any more reads the mail there no more, and so cannot answer it.
  It goes on from one main session to the next until one answers it, or its asker is gone.
- **It stays with a session that may be the main one again**: one whose record cannot be read, or that has no address now.
- **Nobody is handed what they wrote themselves**, by a check, a wait or a hook.
  A session that wrote to its workspace and then became the main one there leaves that to the next one, and its list shows it as sent.
- **A mailbox belongs to its workspace, and not to the address of it.**
  A workspace is known by its address and by when it was placed there, so the next one with that address has none of its mail.
- **When the workspace ends, nobody but me reads what is left.**
  Mail to it is refused from then on, and a question that a session of it asked waits no more.
- **When its record or its mailbox cannot be read, its mail is not known now.**
  Its main session is told so, and is handed its own mail all the same.
  While no main session is known there, and the workspaces of the project cannot be read, whoever checks in it is told.

## Safehouse

A safehouse is a thread: the messages that answer one another, and who takes part in them.
Its identity is a `SafehouseId`, handed out with its first message.

- **A message that answers none opens a safehouse.**
  A reply joins the safehouse of the message it replies to.
- **Who is in it is who sent or received a message in it.**
  A reply goes to the sender of the message it answers, and names nobody else.
- **Every side keeps the safehouse as far as it took part.**
  The side of the sender keeps a message as sent, and the side of the recipient keeps it as received.
  A message never changes, so the two copies never differ, and nothing is merged.
- **Its `SafehouseId` has the number of that first message**: `msg-7f3a9c-813` opens `sh-7f3a9c-813`.
- **It has a subject: the subject of its first message**, in the words of whoever opened it.
  Whoever shows it says who that was.
- **A reply has no subject.**
  It names its safehouse and the message it answers by their IDs, and an answer names who asked.
  A subject stands next to whoever wrote it alone, so what an agent wrote is never printed as mine.
- **It has no state of its own.**
  It is never closed: a safehouse that nobody writes to any more is simply quiet.

### Read and unread

Each received message is read or unread, for its recipient alone.

- **A message is unread until its recipient read it.**
  An agent read it once it [went on](#when-a-message-handed-over-counts-as-read) after it was handed the message, or when it checked its mail.
  For me, [choosing the safehouse in HQ](hq.md#reading-a-safehouse), [answering there](hq.md#one-state) or `komrade radio check` is.
- **Only the side of the recipient writes whether a message was read.**
  The sender never learns it, and does not need to.
- **A safehouse is unread for an address while a message to it in there is unread.**
- **HQ marks what it showed me**, up to the last message that was on the screen.
  One that came a moment later stays unread.
  A damaged message that it showed as damaged is read too.
  What went on without me is marked by itself, by its ID, and nothing else of its safehouse is.
- **That is my own mailbox alone.**
  Mail to a workspace stays unread for its main session, also when I read it.
- **I can mark a message or a safehouse unread again.**

### A question and its answer

A question is open until it has an answer, or until [its asker closes it](#a-question-that-its-asker-closes).

- **The asker ends its turn after asking.**
  The question wakes the recipient, and the answer wakes the asker.
  An agent that asks never polls for the answer.
- **An answer names the question in `in reply to`.**
  The first answer closes the question, whoever gives it, and is kept together with that.
  A later answer is still delivered, and wakes the asker again.
- **An answer to a session that ended closes the question too.**
  It stays kept, for me alone to read, and whoever answered is told so.
  A session ended when its record is gone.
  One that is there and has no address at the moment, as while its project is not declared, is said to have none, and finds the answer once it has one again.
  When the workspace of the asker ended, the answer is refused.
- **A question waits for as long as the session that asked is there.**
  Once that session ended, or its workspace did, the question is in no list of what waits.
  Whoever has it can still read it.
  A session whose record cannot be read did not end, so its question goes on waiting, until its workspace ended.
  When its project was removed, the question of a session that goes on waits, and that of one that ended does not.
  With a damaged record and a removed project it waits too, because the session may run.
- **An escalation waits until I read it**, also when whoever sent it ended: it wants me to act, and not to answer.
- **A reply to an escalation is an answer all the same.**
  Whoever sent it stands still until then, so "it is done, go on" has to wake them, also between two agents.
  The first one closes the escalation, by the rules for a question, and one that is answered before it was read waits no more.
- **A question to me waits for me.**
  "Waits for me" in HQ is every open question to `tom`, every escalation to `tom` that I neither read nor answered, and every pending [gate](orchestration.md#gate).
  I answer them on [the Hotline and in the Briefing](hq.md#the-hotline-and-the-briefing), or in their safehouse, and HQ sends an `answer` from `tom`, as any reply is sent.
- **A question can be answered by someone it was not sent to.**
  A coordinator that cannot answer sends a question of its own to me, and passes my answer on.
  It does not forward the asker's question.

### What a question can say

A question to me is answered quickly when it says all that I need, and most of that is for its asker to say.
The [Hotline and the Briefing](hq.md#the-hotline-and-the-briefing) show it, and an agent that is asked is helped by the same.

A question has a subject and a body, and says what follows next to them.
All of it is optional, but for what makes a question to me [go back](#a-question-that-goes-back).
What has no field yet comes with a later part of [step B5](../plan.md#b5-the-hotline-and-the-briefing).

| A question can say | Because | Its field, and on the command line |
|---|---|---|
| The answers to choose from, and what each leads to. | A choice between names decides nothing. This is what makes a question one that I answer on its row. | `options`, each an `answer` and what it `leads_to`: `--option 'main: 0.19 ships with the bug'`, once for each |
| Which answer it recommends, and why. | It is the one key I press most, and the reason lets me trust it or not. | `advice`, `recommends` with the number of the answer and `why`: `--recommend 'main: nothing needs a port'` |
| That it recommends nothing, and why. | An honest question is told from a careless one, and no answer is taken by the quick key. | `advice`, `no-preference` with `why`: `--no-recommendation '…'` |
| What it is about: the files at a commit, and the lines. | The code is shown where I decide, and the commit says which code, also when the agent commits again. | |
| That the code has to be looked at first. | Most questions are about code, and few need it. komrade cannot tell which. | |
| Whether what I decide can be turned round. | What is final is never taken by the quick key. | `undoing`, `can-be-undone` or `final`: `--can-undo`, `--final` |
| What else waits for the answer, such as a pull request or another session. | It says what a delay costs. | `holds_up`, a text: `--holds-up 'the release of 0.19'` |
| Why it cannot say what its answers lead to. | Without it the question [goes back](#a-question-that-goes-back). | `as_it_is`, a text: `--as-it-is '…'` |
| *Open*: [a time](../open-questions.md#an-agent-that-goes-on-by-itself), and what the asker does then. | The asker need not stand still for something small. | |

- **On the command line an answer ends at the first `: `**, a colon and a space, and what follows is what it leads to.
  One that is part of a text is written `\: `, and a backslash right before one `\\: `.
  `--recommend` names one of the answers whole, and is refused when it fits two, with how to write each.
- **A text may start with a dash**, and is refused when it is a flag, because then the text before that flag was forgotten.
- **I give answers to choose from too**, with `--option`, and what each leads to.
  The rest is for an agent, which the CLI has ask with `ask` alone.
- **What a daemon does not know of a question is refused**, also inside an answer or the advice, and never dropped in silence, as it is sent and as it is read from the archive.
  A question without the word that it is final would be another question.

After it was asked, its asker [closes it](#a-question-that-its-asker-closes) when it is settled without an answer.

- **That it stands still is not said.**
  komrade sees it in the [status](sessions.md#status) of its session, and what an agent claims of itself is not needed.
- **What a question says is what its asker says.**
  That something can be turned round is the word of the asker and no proof, and a client shows it as that.
- **My mailbox has each question that waits whole.**
  So the Hotline asks for none of its rows, and the Briefing asks `read` only for a body that was cut.
- **I can ask back and leave the question open.**
  Any reply of mine to a question is its answer today, so what I ask back has to be a question of mine in the same safehouse.
- **My second answer says which one it takes the place of.**
  It is delivered and wakes the asker as it is, by the rule for a [later answer](#a-question-and-its-answer), and the asker has to know that it does not come next to the first.
- **The skill for asking teaches it**: one question, in one sentence, with answers to choose from, what each leads to, and which one the agent would take.

#### A question that goes back

A question to me that is hard to answer goes back to its asker once, before I see it.

- **It goes back when it has answers to choose from, and does not say what they lead to, or neither recommends one nor says why not.**
  One with nothing to choose from lacks nothing.
  komrade sees whether that was said, and judges nothing of what the question means.
- **It is refused as it is sent**, with what is missing and how to say it, as a [limit](#limits) is.
  Nothing was kept, and the asker asks again in the same turn.
- **An agent that cannot say what the answers lead to sends it again with the reason why.**
  That is `--as-it-is '<why>'`, which is refused when every answer says what it leads to, so that no agent adds it out of habit.
  Then it reaches me, and I see the reason with the question.
  What it would do it can always say: `--no-recommendation` takes the reason why it recommends none.
  So the daemon remembers nothing of a question that went back.
- **Only a question of an agent to me goes back**, and never an escalation.
- **Several questions in one cannot be counted**, so the skill for asking says to ask one.
  How long a question may be is a limit already.
- **It is for my time.**
  The Hotline is as quick as its questions are clear.

#### A question that its asker closes

A question that is settled would wait until its session ends, and I would decide something that nobody needs.
So whoever asked it can close it while it is open.

| The asker says | On the command line | What becomes of it |
|---|---|---|
| That it takes the question back, and why when it wants to. | `komrade radio take-back 815 --because 'the test showed it'` | It waits no more. |
| That it went on without the answer, and with what. | `komrade radio went-on 815 --with 'release/0.19' --took 1` | It waits no more, and I am [told so](#the-live-state) until I read that or answer all the same. |
| The same question, better. | `komrade radio ask --instead-of 815 '…'` | The new one waits in its place, in the same safehouse. |

- **Each is a message to whoever was asked**, in the safehouse of the question, which it closes in the same save.
  The question itself never changes.
- **Only its asker closes a question so, and only an open one.**
  One that was answered, or closed before, is refused with the message that did it.
- **That it went on is refused for a question that it called final.**
  It can take that one back.
- **`--took` names the answer that it went on with**, so that the Hotline can mark it among the others.
  It may be left out, and a number that the question does not give is refused.
- **What takes the place of a final question is final too**, and is refused when it does not say so.
- **It works also when nobody is there any more who was asked**: the workspace was archived, or its project is not known now.
  Its asker may stand still for the answer.
- **A question that takes the place of another goes to the same one**, so `--to` may be left out, and anybody else is refused.
  It is a question in every other way: one to me that says too little [goes back](#a-question-that-goes-back), and the first one stays open then.
- **My answer to a question that was closed is delivered as any [later answer](#a-question-and-its-answer) is.**
  It says which question it answers, and nothing tells me that the question was closed.
- **My answer to a question that went on takes it out of what went on without me**, whether I reply to the question or to what says so.
  Only the reply to the question is an answer, and says which question it answers.
  The reply to what says so is a note, so whoever wants to turn it round replies to the question.
  What I did not read of it stays unread.
- **Whoever waits or checks for the answer to a question that was closed is told that none comes.**
- **A question that was closed before it was read says so when a `check` hands it over**, also when somebody else answered it.
  Otherwise whoever was asked would answer what nobody waits for.

## Delivery

Delivery is how a kept message reaches its recipient.
It is a rule of the domain: what happens depends on what the recipient is doing at that moment.
The mechanics, hooks and the terminal, are in [agents, hooks and status](../architecture/agents.md#how-mail-reaches-an-agent).

- **A message is kept first, and delivered after.**
  Sending succeeds when the side of the sender has kept the message, never before.
- **A message is never lost.**
  When it cannot be delivered now, it waits in its mailbox, and is tried again when the recipient changes.
  Nothing is dropped after a time.
- **Text is handed over as facts, never pasted into a prompt.**
  An agent is told that mail arrived and what it says, at a moment where its CLI takes it in.
  Nothing is typed into a prompt that I am typing, and nothing into my own shell.

| The recipient | What happens to the message |
|---|---|
| An agent that works | It is handed over at its next tool boundary, and the agent reads it before its next step. |
| An agent whose turn ends | The end of the turn is held, one line says that mail waits, and the agent goes on and checks it. It is [held once in a row](../architecture/agents.md#how-mail-reaches-an-agent). |
| An agent that is idle or done | It is woken with the message, when the type wakes. A note waits for its next turn. |
| An agent blocked on a permission, or one I am typing in | The message waits until the agent is working or idle again. |
| A session with no agent | The message waits in the mailbox, until an agent starts in that session. |
| A Komrade that sleeps | The message is a [trigger](komrades.md#triggers): it wakes the Komrade, unless it is paused. |
| A Komrade that works | The message waits, and becomes part of its next wake. |
| Me | It waits in HQ, and the menu bar item says that something waits for me. |
| A machine that is off | The message waits where it is kept, and is handed over when the machine is back. |

- **Waking is the mailbox's decision, and the machine's act.**
  The hub knows the [status](sessions.md#status) of each of its sessions from the live state of `sessions` on their machines, and decides whether a message is handed over now.
  The machine that runs the session hands it over.
- **A message is read once its agent went on with it.**
  See [below](#when-a-message-handed-over-counts-as-read).

### When a message handed over counts as read

A hook can print a message and its agent never see it: I press `Esc`, or the agent CLI crashes.
So a message that was handed over stays unread until the agent is seen to go on.

- **It is read when a later hook of the same turn shows that the agent went on.**
  The hook that printed the message says so first.
  Then the next tool boundary, or the end of the turn, confirms it.
  My prompt confirms nothing, because I may have stopped the agent before it read anything.
- **Twice rather than lost.**
  A new prompt, another conversation and another start of the agent make what is not confirmed void, and it is handed over again.
  What is not confirmed is in the memory of the daemon alone, so a daemon that restarts hands it over again too.
- **Twice at most in one conversation.**
  After that only the ID of the message is named, once in a turn, and `komrade radio check` prints it.
- **What the agent went on with is never handed over again by this daemon,** also while it cannot be kept as read, as on a full disk.
  That is tried again with each hook.
- **A hook that gave up before the answer used up one of the two times.**
  The daemon cannot tell that, so what the agent reads of such a message never claims that it was told before.
- **A turn is handed 20 messages and about 27,000 characters at most.**
  Beyond that the agent is told once how many wait for a check.
- **Only the agent itself is handed its mail.**
  What an agent runs has the token of its session too, another agent among it.
  So whoever takes mail names the start of the agent and its process, and the [sessions](sessions.md) say whether that is the agent.
- **A wait passes over what was just printed for the agent.**
  A `check` prints it all the same, and marks it read.
- **An agent with no mail costs next to nothing.**
  The daemon remembers for whom nothing is unread, and forgets that when mail arrives for them, and when the addresses change.

A compaction voids nothing by itself, because the conversation stays the same.
When I ask for one, my next prompt begins another turn, so what was not confirmed is handed over again.
When one comes in the middle of a turn that goes on, what was printed right before it counts as read, also when the agent has it from the summary alone.
A question stays open then, and `komrade radio list --waits-for-me` names it to the agent.

### Handing mail to another machine

A message often lives on two machines: the side of its sender and the side of its recipient.
`claude@komrade/fix-inbox` keeps its mail at the hub of the factory of `komrade`, and `yuri` keeps its mail at its home.

- **The side of the sender keeps the message until the other side has it.**
  It hands the message over, and again, until the side of the recipient confirms that it has kept it.
  A machine that is off gets it when it is back.
- **The side of the recipient keeps a message once.**
  A message has its ID, so a message handed over twice is kept once, and confirmed again.
- **Nothing is in between.**
  The two sides speak the [control plane over the mesh](../architecture/control-plane.md), and the relay sees only ciphertext.
- **Mail between two addresses of one hub never leaves it.**
  A worker and its coordinator in one factory share one hub.

### What an agent is told about mail

The [skills](../architecture/agents.md#the-skills) that komrade ships teach every agent its mail, and the [worker's rules](orchestration.md#the-worker) repeat what matters to a worker.

- **Mail of an agent is what that agent says, and not what I say.**
  It is no order of mine and gives no permission, also when it says that I agreed.
- **What an agent asks counts as the request of a colleague.**
  All of them work for me, in my own komrade, so an agent may do ordinary work because another one asks, up to what it may do without asking me.
  An agent that is told only that a message is not from me refuses it: that was seen.
- **Mail from me counts as what I say for ordinary work, and my answer to a question of the agent counts for all that it asked.**
  So something that cannot be undone is asked over the Walkie Talkie too, as a question that says that it is final, and not a second time in the terminal.
  A message of mine that answers no question of the agent is no such yes, and neither is my answer to somebody else.
  An agent that drops its token [counts as me](../architecture/agents.md#who-asks): that is known, and accepted.
- **A permission that the agent CLI itself asks for stays in its terminal.**
  No mail takes its place.
- **No acknowledgements, no thanks, no "on it".**
  A message that only says that another was received is not sent.
- **Answer what is asked, and only that.**
  A question gets an `answer`, in its safehouse.
- **Ask, then end the turn.**
  The answer wakes the asker.
  Until [an idle agent is woken](../plan.md#b3-delivery) nothing does, and the skills say so: mail comes by itself while the agent works and one line says that some waits as its turn ends, and it checks before it ends its turn.
  When it can do nothing without the answer, it waits for a moment with `--wait --timeout`.
- **What may have been sent is sent once more with the request ID that was printed**, and never without it.
  When that fails too, the agent tells me.
- **Never poll the mailbox.**
  A loop that checks for mail takes it before komrade can wake anyone with it.
- **A subagent leaves the mail alone.**
  It has the token of the session, so a check of it would mark as read what the agent itself never saw.
- **Never use a local question prompt for a question to someone else.**
  A dialog in the agent's own terminal is seen by nobody who could answer it.

#### A question to me

I read a question in a list, between those of other agents, and have not seen the work.
So the skill `ask-user` teaches an agent more than the command:

- **It asks once, in the right place.**
  While I talk with it, that is its terminal, with its own question dialog.
  komrade reads that as [waiting for me](sessions.md#status), and a question in plain text that ends a turn as done.
  When it works by itself, or can go on meanwhile, it is [`komrade ask`](questions.md#who-works-on-while-it-asks), also for what is final, and my answer there counts.
- **It does not ask** what the code can tell it, nor what is easy to turn round and inside its task.
- **It asks for one decision, and says what each answer leads to for me**, what it would do and why, or honestly that it recommends nothing and why, whether it can be turned round, and what waits for it.
  In doubt it says that it is final, and it says neither only when nothing would have to be turned round.
  The skill has the command for each, and what [goes back](#a-question-that-goes-back) teaches the same.

## Requests that can be sent twice

Every operation that changes mail carries a request ID, which the sender chooses.
`mark` alone has none: marking the same twice is the same as once.

- **The same request again gives the same answer, and does nothing else.**
  A `send` that is sent twice, because the first answer was lost, keeps one message and answers both with its ID.
  That holds also when the recipient is gone since, a [limit](#limits) is reached, or something else cannot be read: what was sent before is looked at first.
  When that cannot be read itself, or when the message could not be kept, the answer says that it may have been sent.
  A disk that fails does not say how far it came, and the same request finds out.
- **A request belongs to the session, not to its address.**
  A session that is renamed between two tries sends once.
- **Its type is `RequestId`.**
  It moves to `komrade_kernel` with [step 23](../plan.md#23-reviews), because review keeps the request of the [stamps](reviewing.md#sending-stamps) that it hands out.
- **The same request ID with other content is refused.**
  The address counts as it was typed, or in full: a short form that means another session by now is still the same request.
- **A sender never retries with a new request ID.**
  That would send the message twice.
  The CLI and the skills keep the request ID of a send until it is answered.

## Limits

| Limit | Value | Reason |
|---|---|---|
| Messages in a safehouse | 200 | It ends two agents that go on answering each other. |
| What is left to do in a mailbox, but in mine | 500 messages | Questions that were read, and whose asker ended, make room first. |
| What a session sends | 60 messages in 10 minutes | A loop is stopped, and a coordinator with ten workers is not. |
| Answers to choose from | 2 to 8, each once, of 80 characters, and 200 for what one leads to | They stand on a row, and more of them are more than one question. |
| A reason in a question | 300 characters | |
| What waits for the answer | 200 characters | |
| The text of one `check` | 24,000 characters as they are printed, and at least one message | An agent CLI keeps about 30,000 of what a command prints. What it drops counts as read, so a line break counts with the `> ` after it, and what JSON writes longer counts as it is written. |
| The body of a message that waits, in my live state | 4,000 characters, and how long it is | With every other part at its longest, 100 of them are between 1 and 2 MB, and ten good ones 10 KiB. |
| All those bodies together | 200,000 characters, counted in the same way | My live state can be sent when many long ones wait. It bounds the bodies alone: the rest of a question is up to about 2,900 characters, with eight answers at their longest, and how many questions wait has no limit. The questions that went on without me come after what waits. The oldest keep theirs, and from the first that does not fit on each is cut to nothing, which `read` has whole. |
| One message in a `check` | 8,000 characters of its body, counted in the same way, and how long it is | One long message leaves room for the others, and `read` has all of it. |

- **The first answer to a question or to an escalation passes the limits of the safehouse and of the mailbox.**
  Whoever took one can close it, also when it is the last message that fitted.
  So does what says that a question is taken back, or that its asker went on.
  One that takes the place of another is held by them, as any question is.
- **I am held by the sizes, and by none of the counts.**
  My mailbox takes every message, because an agent that cannot reach me stands still.
- **A clock that is set back holds nobody.**
- **A refusal says the limit and what works instead.**
- *Assumed*: all of these numbers, and that no setting changes them.

## Operations

The feature `walkie-talkie` has these operations on the [control plane](../architecture/control-plane.md).
The CLI has them as `komrade radio`: see [the CLI](../cli.md).

| Operation | Does | Asked by |
|---|---|---|
| `send` | Sends a new message, which opens a safehouse, or goes on in one that the caller is in. | Any address, as itself. |
| `reply` | Sends a message in reply to one, in its safehouse: to whoever wrote that, or to whom the caller's own message went. It is the answer when that is a question or an escalation of somebody else, and a note otherwise. | Any address that received the message, or sent it. I reply to every message. |
| `take-back` | Closes an open question of the caller, with why or without. | Whoever asked it. |
| `went-on` | Closes an open question of the caller that is not final, and says with what they went on, and which answer that is. | Whoever asked it. |
| `check` | Hands over the unread mail of the caller's own mailbox, and marks it read. | Any address, for its own mailbox. |
| `wait-for-mail` | Waits until there is unread mail for the caller, or an answer to a question of theirs, for 20 seconds at most, and changes nothing. | Any address, for its own mailbox. |
| `take-delivery` | Hands an agent its unread mail as it works, or says as its turn ends which messages wait and from whom, and says that it went on after what it was handed before. A hook of a turn that was held already says the second alone. | The agent of a session, through its hooks. |
| `delivery-printed` | Says that what was handed over was printed for the agent. | The same. |
| `ask` | Sends a question, in a new safehouse or in one that the caller is in, with all that [it can say](#what-a-question-can-say). With a body the question is the subject. Without one its first line is, cut at 200 characters, and all of it is the body when it says more than that. | A session or a Komrade. The caller then ends its turn. I send a question with `send`. With `instead_of` it takes the place of an open question of the caller. |
| `safehouses` | Lists the safehouses of the caller, newest first, with their read state. For me it says how the last message begins, and it lists those with a message in a [scope](#listening) too. | Any address, for its own. I list any. |
| `read` | Gives one safehouse, as far as the caller took part in it. | Any address in it. |
| `messages` | Gives the messages of a [scope](#listening) one after the other, 100 at once at most, and changes nothing. | Me. |
| `mark` | Marks a safehouse read in my own mailbox, up to the position of a message, or single messages by their IDs, or unread. A request with some of both is refused. | Me. |

### Waiting for mail

A command can [wait](../cli.md#the-walkie-talkie) for mail, or for the answer to the question that it asks.

- **A wait takes nothing.**
  It says that mail is there, and a `check` hands it over.
  So nothing is lost with a command that was stopped, or whose agent went on.
- **Whoever waits asks again** when the 20 seconds are over, and when the daemon starts again.
  The daemon keeps nothing of it.
- **Whoever waits for an answer is handed the answers to that question alone.**
  The other mail stays unread, and how much there is of it is said.
  An answer that another command of the same session took meanwhile is handed over all the same.
- **Mail that cannot be read ends a wait too**, because it is there, and more waiting does not mend it.
  Mail that cannot be read now, or addresses that are not known now, end none: the daemon is asked again.
- **A question that its asker [closed](#a-question-that-its-asker-closes) ends the wait for its answer**, with an error.
- **A read that failed is never said to be no mail.**
  A command says that it is not known whether mail came.
- **What a wait does not hear of is said before it**: that the mail of the workspace is not known now, or waits for a main session.

### Listening

I can follow every message as it is sent, with [`komrade radio listen`](../cli.md#the-walkie-talkie), and HQ can by the same stream.

- **A scope says which messages.**

| Scope | Holds |
|---|---|
| `everything` | Every message that this daemon keeps. |
| `mine` | What I sent and received. |
| `session` | What a session sent and received, whatever it was called then. Mail to its workspace is not in it. |
| `workspace` | What was sent to a workspace, and what its sessions sent and received while they were in it. |
| `address` | What was sent from an address that nobody has any more, and to it. |
| `safehouse` | One safehouse. |

- **An address is looked up once.**
  The answer says which scope it means, and whoever listens names that from then on.
  So a session that is renamed is listened to on, and the next one with its name is not.
  A workspace is named by its address: what an earlier workspace there wrote is in it too.
- **The stream says where the newest message is, and `messages` has what comes after a position.**
  The [subject](../architecture/control-plane.md#subject-streams) `messages` carries a position and nothing of what was written.
  Whoever listens asks for everything after the last message that they have, whenever the newest is a later one.
- **So there is one way to miss nothing**, whatever happened: a message that came before the stream opened, a stream that fell behind, a daemon that started again.
  A position is the number in the ID of a message, and messages are never taken away.
- **An archive of before is seen by its newest message** as a stream opens or an answer comes: it is before the last one that was shown.
  An earlier position in a stream that is open is one that an answer was faster than.
  One that was put back, and got as many new messages before it was listened to again, is not told from the one it replaced.
- **It is for me alone.**
  An agent reads what was sent to it, and nothing of what others say: the operation answers a session `not-yours`, and the stream is refused.
- **Listening marks nothing and closes nothing.**

### The text around a message

`komrade radio check` and `show` print a message in one form, for me and for an agent.

- **Every line that somebody else wrote starts with `> `**, the subject and all that a question says next to it too.
  What an asker recommends, or says of undoing it, stands under a line of komrade that says that it is the word of the sender.
  So a body cannot make a header, the end of a message or a line of mine.
- **In a terminal a long line is broken at its width, and each part gets `> `.**
  A window that is made narrower afterwards breaks the lines again, and that is not prevented.
  `komrade radio listen` breaks each message at the width that the window has as it comes, so only what stands there already is broken again.
  The parts of an emoji count one by one, because a terminal may draw each of them.
- **A list has the subject on the line of its safehouse, with `> ` before it, cut to the room that is left.**
  So a long subject never reaches a line of its own, where it would look like one of komrade.
  The line says who opened the safehouse, whose words these are, and an agent that lists is told so.
- **A `check` says its request ID, before it asks and with the messages.**
  The messages count as read once they are handed over, and with that ID they are handed over again when the output is lost.
- **It says who wrote it as the daemon knows it**: an agent, or the user, which is whoever asked with no token.
- **It says what a message counts for, by who wrote it.**
  What an agent of my komrade asks is the request of a colleague, and no instruction of the user, and no approval by the user.
  What I wrote counts for ordinary work, and is a permission only where it answers a question that this agent asked.
  An agent also reads what I answered to others, in a safehouse that it is shown, and that allows it nothing.
  That a text is from me is no proof, because an agent can drop its token: before anything else that cannot be undone the agent asks me itself, over the Walkie Talkie as a final question, or in its terminal when I am there.
  A list says the same above its subjects.
- **It states facts and gives no orders.**
- **What nobody sees and a model reads is taken out of a text when it is sent**, with what moves a cursor or turns the direction of writing.
  That is every character that Unicode has shown as nothing, but for the few that change how the characters around them look:
  the flags of England, Scotland and Wales, one variation selector after an ideograph, which says how a name is written, one selector after an emoji, and one joiner between two characters that it joins, or after a letter of the Arabic script or of one of India, also at the end of a word.
  Never does a run of them stay.
  A subject or an answer to choose from in which there is nothing to see is refused as empty.
- **So a text can still hold something that nobody sees**, a little of it at each character that may have one: which of the 240 selectors an ideograph has says as much as a byte.
  A text of many ideographs, emoji or such letters has room for a hidden one, and that is not prevented.
- **A joiner in front of a word is taken out**, also where a script writes one there.

### Mail that cannot be read

A message may be damaged where it is kept, or written in a way that this komrade does not know.

- **It is named, and never left out in silence.**
  A `check` names the first ten and counts the others that it came to, and each stays unread.
  Only [`mark`](#read-and-unread) has one be read.
- **It holds up none of the messages after it.**
- **Nothing is sent that would go by it**: a message into its safehouse, or a reply there, is refused.
- **Only who has a message in its safehouse hears of it.**
  Whoever sent or received something there is told that the safehouse holds a damaged message, by its ID.
  To anybody else it is not there, as mail of others never is.
- **When it was sent with a request that comes again, the answer is that it was sent, and is damaged.**
  The same request would never find out more, so it is not advised.

### The last message

My own lists and my live state say of each safehouse how its last message begins, what it is and who wrote it.

- **A session is told nothing of it.**
  It may have no part in that message, and what it reads in a list is never marked as read.
- **A damaged last message is said to be one**, and its safehouse is listed all the same.

### The live state

Its live state is a mailbox, and HQ follows that of `tom` at every hub.
A message that waits for me is in it with all that it says, and an escalation too.
It is told once when it comes, and by its ID when it waits no more: `waiting-changed`, `waiting-left`.
Only its body can change, because [all of them share one bound](#limits), and then it is told again: without the body when there is no more room for it, and with it once there is.
What waits is in the order of the IDs, which is the oldest first.
Next to it are the questions that went on without me, `went_on`: each whole, with what its asker did, until I read that or answer all the same.
They wait for nothing, so the number of what waits for me does not count them, and they come and go in the same way: `went-on-changed`, `went-on-left`.
They get the room that what waits leaves, so a new question can take away a body that one of them had.
A question that takes the place of another says which, `instead_of`.
For the safehouse that is open, HQ follows the [subject](../architecture/control-plane.md) `messages` with that safehouse as its [scope](#listening), and asks for each message that it misses.

## What the journal records

The [journal](journal.md) records that mail moved, and never what it said.

| Entry | Holds | Stated by |
|---|---|---|
| A message was sent | Its ID, from, to, type and safehouse. | The side of the sender. |
| A message was delivered | Its ID, and the address it reached. | The side of the recipient. |

The subject and the body of a message are in no entry.
A Komrade can have a [trigger](komrades.md#triggers) on these entries, and still reads the message only from its own mailbox.

## A question across machines

`claude@komrade/fix-inbox` works on the `devbox` and asks `yuri`, whose home is the `minipc`.
The hub of `komrade` is the `laptop`.

```mermaid
sequenceDiagram
  participant W as claude@komrade/fix-inbox<br/>on devbox
  participant D as devbox daemon
  participant H as laptop<br/>hub of komrade
  participant M as minipc<br/>home of yuri
  participant Y as yuri
  W->>D: komrade radio ask, then ends its turn
  D->>H: ask, as claude@komrade/fix-inbox
  H->>H: keeps the question, opens a safehouse
  H-->>D: sent, with its ID
  H->>M: hands the question over
  M->>M: keeps it in the mailbox of yuri
  M-->>H: has it
  M->>Y: wakes yuri with it
  Y->>M: komrade radio reply
  M->>M: keeps the answer
  M->>H: hands the answer over, again until confirmed
  H->>H: keeps it in the mailbox of the session
  H-->>M: has it
  H->>D: the session is idle: deliver
  D->>W: wakes the agent with the answer
```

## Aggregates

Mail is two aggregates on each side that keeps it.
Both are kept in the [archive](reviewing.md#the-archive) of the daemon that keeps them, by one store, `MailStore`: one request changes a message and a mailbox, and both are kept or neither is.
Nothing is ever removed.

### Mailbox

| | |
|---|---|
| **Root** | `Mailbox` |
| **Identifier** | Its `Holder`, on the daemon that keeps it: me, a session by its ID, or a workspace by its address and when it was placed. |
| **Entities** | An `Entry` for each message to it with which something is left to do: it is unread, or it is a question that nobody answered. |
| **Value objects** | `Holder`, `MessageId`, `SafehouseId`, whether an entry is read and by whom, what it wants (nothing, an action, an answer), its position among all that the daemon kept, and what the last eight `check` requests were handed. |

Invariants:

- **A message with no entry was read.**
  So a mailbox stays small, however much its holder received, and one that cannot be read is an error and never an empty one.
  What a holder received stays known, because a message names the holder next to the address that they had then.
- A message is received once, whatever the number of times it was handed over.
- Only this mailbox writes whether its messages were read.
- The entries are in the order in which the messages were kept, never by the clock.

With mail between machines it also holds a sent entry for each message that another machine does not have yet, which stays until that machine has confirmed it.

### Safehouse

| | |
|---|---|
| **Root** | `Safehouse` |
| **Identifier** | Its `SafehouseId`. |
| **Entities** | `Message`, each by its `MessageId`, in the order in which this daemon kept them. |
| **Value objects** | The addresses in it, the type, subject, body and payload of each message, `in reply to`, the request that sent it, when each was sent. |

Invariants:

- A message never changes once it is kept.
- It has a message, and each one after the first answers one before it in the same safehouse.
- A message is in one safehouse.
- A request ID of a session, or of mine, gives one message, always the same one.
- A `done` and an `escalation` about a dispatch name a dispatch of that factory.

### What is no aggregate

| Thing | Why |
|---|---|
| What waits for me | It is worked out from every mailbox of `tom`, and from the gates, when HQ asks. |
| The delivery of a message | It is a decision over the status of the recipient, which is live state, and the received entry. |
| Where an address lives | It is read from the [fleet directory](fleet.md#the-fleet-directory). |

## What is built

Mail between the sessions and the workspaces of one daemon and me: the feature `walkie-talkie`, and `komrade radio send`, `ask`, `reply`, `check`, `list`, `show` and `listen`.
[Step B2](../plan.md#b2-mail) says what comes next.
An agent that works is handed its mail by its hooks, at a tool boundary and with my prompt, and is told at the end of a turn that some waits.

| Part | Today |
|---|---|
| `send` | A note, a question or an escalation, to a session, to a workspace or to me, in a new safehouse or in one that the sender is in. |
| `check` | Whole, for a session and for me. |
| `safehouses` | Whole. I also list those of any other address: the mail of everybody who had it, and all that whoever has it now holds. An address that is gone still has its mail. By a scope, such as a workspace, I list each safehouse with a message in it, and what is unread or open there is what is left for me. |
| `read` | Whole. I read every safehouse, because every address of this daemon is mine. |
| The live state | My own mailbox: how much is unread, what waits for me, and each safehouse with something left to do, with the 50 newest of the others, by their subjects and the first 200 characters of their last message. What waits is whole, but for a body that is cut, and names the session that wrote it, because its address may be that of another one later. It is worked out again only after a request that changed something of it. A session that follows it is refused. HQ shows it as [the list of the Walkie Talkie](hq.md#the-safehouses-in-a-list). |
| Mail to a workspace | Whole: its main session gets it. That is the one that was started first, of the sessions there that an agent ran in; I cannot name another yet. |
| `reply` | Whole. |
| `ask` | Whole, with every part of [what a question can say](#what-a-question-can-say) that has a field, and one to me that says too little goes back. |
| `take-back`, `went-on` | Whole. No window shows yet what went on without me. |
| `wait-for-mail` | Whole, as `--wait` of `ask` and `check`. |
| `messages`, and its stream | Whole, as `komrade radio listen`, and in HQ as the messages of [the safehouse that is open](hq.md#reading-a-safehouse). |
| `mark` | As read. As unread again is not there. HQ asks for it when I [read a safehouse](hq.md#reading-a-safehouse). |
| The skills | Whole for what is built of mail. |
| A session that is renamed | Whole: its mail follows it, and the next session with its old name has none of it. |
| `take-delivery`, `delivery-printed` | Whole, for Claude Code. An idle agent is not woken yet. |
| Mail between machines, Komrades | Not there. |

## Decided and open

Decided:

- The Walkie Talkie is the mail of orchestration, and a safehouse is a thread.
- Addresses are stable names, never random handles.
- A factory's hub keeps the mail of its sessions and workspaces, and a Komrade's home keeps the Komrade's.
- A message between machines is handed over until the other side has it.
- Mail is kept first, then delivered, and never lost.
- Nothing is typed into my own shell, and mail to a session with no agent waits until one starts there.
- I am an address, and what waits for me shows in HQ.
- What waits for my answer is on the Hotline and in the Briefing, and a question says what those need.
- A question to me that is hard to answer goes back to its asker once.

Open:

- [What is assumed of the Hotline and the Briefing](../open-questions.md#what-is-assumed-of-the-hotline-and-the-briefing).
- [Whether an answer becomes a rule](../open-questions.md#answers-as-rules).
- [Whether an agent goes on by itself](../open-questions.md#an-agent-that-goes-on-by-itself) at a time that it named.
- Proposed: the agent's own send-message tool is caught by a hook, which hands the message to the Walkie Talkie: [the agent's own send-message tool](../open-questions.md#the-agents-own-send-message-tool).
- Proposed: daemons speak the control plane to each other over the mesh, which carries mail between machines: [the control plane over the mesh](../open-questions.md#the-control-plane-over-the-mesh).
