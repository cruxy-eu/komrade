# The Walkie Talkie

The Walkie Talkie is mail between [addresses](workspaces.md#address): sessions, workspaces, Komrades and me.
A [free session](sessions.md#the-free-session) has no address, so it takes no part in it.
An agent asks another agent something, a worker reports that it is done, I tell an agent something, and it replies.
What an agent wants me to decide is no mail: it asks with [`komrade ask`](questions.md).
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
  What they write to me is in HQ, and my reply goes back from there.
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
| Type | What kind of message it is: see [types](#types). | `note` |
| Subject | One line, of 200 characters at most. | `Which base for the stack?` |
| Body | Text of at most 64 KiB, which may be empty. A longer text is a file, and the message names its path. | |
| Safehouse | The [safehouse](#safehouse) it belongs to. | `sh-7f3a9c-809` |
| In reply to | The message it replies to, when it replies to one. | `msg-7f3a9c-811` |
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

komrade has three types of message.

| Type | Says | Payload |
|---|---|---|
| `note` | Whatever one address has to say to another: that something is so, what it wants to know, or its reply. | None. |
| `done` | A worker finished its dispatch. | The task, the dispatch, the outcome (`succeeded` or `failed`), the files it changed and the path of a report, when it wrote one. |
| `escalation` | The work of the sender stands still until the recipient, another agent, acts. | The task and the dispatch, when it is about one, and the stop reason when komrade sent it. |

- **A question between agents is a message with a question mark**, and has no type of its own.
  komrade does not know which message asks something, so nothing of it is open or closed, and whoever is asked replies as to any other message.
- **A reply is a message that names the one it replies to**, and nothing more.
  Whoever reads it sees whose message that is, because a yes counts for whoever asked alone.
  A message that is sent into a safehouse with `--in` is one of its own: it has a subject, comes after the last one there, and replies to none.
- **`done` is for [orchestration](orchestration.md).**
  It is sent once, by a worker, about its own dispatch.
- **Any session may send an `escalation`**, to another agent that can act, when its work stands still until that one does.
  komrade itself sends an `escalation` when a worker's turn ended with no report: see [supervision](orchestration.md#supervision).
- **A type has no priority.**
  An escalation [wakes an agent that is idle](#who-is-woken), because the work of its sender stands still, and a note does so only when I wrote it.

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
  What I did not read is their merge.
- **A mailbox belongs to its session, and not to the address of it.**
  A session that is renamed keeps its mail and its safehouses.
  The next session with that name has none of it: it neither checks, lists nor reads what the one before sent or received.
- **Mail to a name that nobody has now is refused**, also when a session had it and was renamed.
  Who had a name last is not kept, and another session may have had it since, so the refusal names the sessions that are there.
- **A mailbox outlives the session it belongs to.**
  What a session that ended did not read stays kept, and I alone see it, with `komrade radio list --address`.
  No session gets it, also not one of the same name.
  What an [address](workspaces.md#address) reaches when it no longer exists is the workspaces' matter.
- **A session with no agent keeps its mail.**
  Whoever sends it is told that no agent of komrade runs there.
  While one is about to start there, that is not known, and nobody is told so.
  The mail waits until an agent starts there, and comes with its first prompt.
  Nothing is ever typed into my own shell.

### The mail of a workspace

- **Its [main session](sessions.md#session) reads it**, with its own mail, in one `check`, and replies to it as itself.
  Nobody else in the workspace does.
- **It waits while no main session is known there**, and the first one gets it.
  A `check` of any other session in the workspace says how much waits for that, and hands none of it over.
- **When another session becomes the main one, that one reads it from then on.**
  What the one before read does not come again: its agent may still go on with what it was handed there, and that counts as read.
  It no longer lists or reads the safehouses of the workspace, but for those that it wrote in.
- **What nobody read stays with a session that may be the main one again**: one whose record cannot be read, which stays the main one meanwhile, or one that has no address now.
- **Nobody is handed what they wrote themselves**, by a check, a wait or a hook.
  A session that wrote to its workspace and then became the main one there leaves that to the next one, and its list shows it as sent.
- **A mailbox belongs to its workspace, and not to the address of it.**
  A workspace is known by its address and by when it was placed there, so the next one with that address has none of its mail.
- **When the workspace ends, nobody but me reads what is left.**
  Mail to it is refused from then on.
- **When its record or its mailbox cannot be read, its mail is not known now.**
  Its main session is told so, and is handed its own mail all the same.
  While no main session is known there, and the workspaces of the project cannot be read, whoever checks in it is told.

## Safehouse

A safehouse is a thread: the messages that reply to one another, and who takes part in them.
Its identity is a `SafehouseId`, handed out with its first message.

- **A message that replies to none opens a safehouse**, unless it says which one it goes into.
  A reply joins the safehouse of the message it replies to.
- **Who is in it is who sent or received a message in it.**
  A reply goes to the sender of the message it replies to, and names nobody else.
- **Every side keeps the safehouse as far as it took part.**
  The side of the sender keeps a message as sent, and the side of the recipient keeps it as received.
  A message never changes, so the two copies never differ, and nothing is merged.
- **Its `SafehouseId` has the number of that first message**: `msg-7f3a9c-813` opens `sh-7f3a9c-813`.
- **It has a subject: the subject of its first message**, in the words of whoever opened it.
  Whoever shows it says who that was.
- **A reply has no subject.**
  It names its safehouse and the message it replies to by their IDs.
  A subject stands next to whoever wrote it alone, so what an agent wrote is never printed as mine.
- **It has no state of its own.**
  It is never closed: a safehouse that nobody writes to any more is simply quiet.

### Read and unread

Each received message is read or unread, for its recipient alone.

- **A message is unread until its recipient read it.**
  An agent read it once it [went on](#when-a-message-handed-over-counts-as-read) after it was handed the message, or when it checked its mail.
  For me, [choosing the safehouse in HQ](hq.md#reading-a-safehouse), [replying there](hq.md#answering-in-a-safehouse) or `komrade radio check` is.
- **Only the side of the recipient writes whether a message was read.**
  The sender never learns it, and does not need to.
- **A safehouse is unread for an address while a message to it in there is unread.**
- **HQ marks what it showed me**, up to the last message that was on the screen.
  One that came a moment later stays unread.
  A damaged message that it showed as damaged is read too.
- **That is my own mailbox alone.**
  Mail to a workspace stays unread for its main session, also when I read it.
- **I can mark a message or a safehouse unread again.**

### Replies

- **A reply names its message in `in reply to`**, and the message that it replies to stays as it is.
  Anybody who takes part may reply, more than once, also to a message of their own.
- **Whoever sent a message can [wait](#waiting-for-mail) for the next reply to it.**
  Nothing else follows from a reply.
- **A reply to a session that ended is kept, for me alone to read**, and whoever replied is told so.
  A session ended when its record is gone.
  One that is there and has no address at the moment, as while its project is not declared, is said to have none, and finds the reply once it has one again.
  When the workspace of the sender ended, the reply is refused.
- **An escalation goes to another agent, and never to me.**
  I would not see one: it is on no list of what waits for me.
  `send` refuses it, and names [`komrade ask`](questions.md), which is for whatever needs me, also for "I am stuck, what now?".
  A note to me stays possible.
- **What an agent asks me comes with `komrade ask`, and is no mail.**
  It is on the list of [the questions](questions.md), with the answers to choose from.
  My answer comes to the agent as mail when [no command waits for it](questions.md#who-works-on-while-it-asks).
- **A coordinator that cannot answer asks me itself, and passes my answer on.**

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
| An agent that is idle or done | [It is woken](#who-is-woken) for a reply, an escalation and whatever I write. A note of another agent waits for its next turn. |
| An agent blocked on a permission | The message waits until the agent is working or idle again. |
| A session with no agent | The message waits in the mailbox, until an agent starts in that session. |
| A Komrade that sleeps | The message is a [trigger](komrades.md#triggers): it wakes the Komrade, unless it is paused. |
| A Komrade that works | The message waits, and becomes part of its next wake. |
| Me | It waits in HQ, unread, until I read it. |
| A machine that is off | The message waits where it is kept, and is handed over when the machine is back. |

- **Waking is the mailbox's decision, and the machine's act.**
  The hub knows the [status](sessions.md#status) of each of its sessions from the live state of `sessions` on their machines, and decides whether a message is handed over now.
  The machine that runs the session hands it over.
- **A message is read once its agent went on with it.**
  See [below](#when-a-message-handed-over-counts-as-read).

### Who is woken

An agent whose turn is over begins another one for what it waits for, and for what waits for it:

| The message | Wakes |
|---|---|
| A reply to a message that somebody else sent, mine too | Yes: whoever asked goes on with it. |
| An `escalation` | Yes: the work of its sender stands still. |
| Whatever I write myself, of either type | Yes, *Assumed*: I wrote it instead of typing it into the terminal, and nobody else begins that turn. |
| A note of an agent | No: it is there in the next turn, whoever begins that. |
| A reply of an agent to its own message | No: it goes to whoever that was sent to, and is one more note to them. |

- Mine are also [an answer](questions.md) that comes as mail, [one that I changed](questions.md#another-answer), and [the stamps](reviewing.md#sending-stamps) that I send.
- What I write to a workspace wakes its [main session](#the-mail-of-a-workspace) alone.
- So a question of an agent to one that is idle waits until that agent begins a turn.
  When the work of whoever asks stands still until then, it is an `escalation`.
- Whoever sends does not choose: the skill says which of the two a message is, and no agent can have its note wake somebody.
- Two agents that reply to each other wake each other, and only the limits of [what a session sends](#limits) and of Claude Code slow them.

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
- **It is printed twice at most in one conversation.**
  After that only the ID of the message is named, once in a turn, and `komrade radio check` prints it.
- **What the agent went on with is never handed over again by this daemon,** also while it cannot be kept as read, as on a full disk.
  That is tried again with each hook.
- **Only a hook that said that it printed the message used up one of the two times.**
  One that gave up before the answer says nothing, and the agent may never have had the text, so the message comes whole again.
  When that word alone was lost, the agent has the text once more than it had to, as long as its turn has room.
  The daemon cannot tell the two apart, so what the agent reads of such a message never claims that it was told before.
- **A turn is handed 20 messages and about 27,000 characters at most.**
  Beyond that the agent is told once how many wait for a check.
- **Only the agent itself is handed its mail.**
  What an agent runs has the token of its session too, another agent among it.
  So whoever takes mail names the start of the agent and its process, and the [sessions](sessions.md) say whether that is the agent.
- **A hook whose output goes to `/dev/null` takes no mail.**
  The hooks of an older komrade may have it so, and an agent keeps its hooks until it exits.
- **A wait passes over what was just printed for the agent.**
  A `check` prints it all the same, and marks it read.
- **An agent with no mail costs next to nothing.**
  The daemon remembers for whom nothing is unread, and forgets that when mail arrives for them, and when the addresses change.

A compaction voids nothing by itself, because the conversation stays the same.
When I ask for one, my next prompt begins another turn, so what was not confirmed is handed over again.
When one comes in the middle of a turn that goes on, what was printed right before it counts as read, also when the agent has it from the summary alone.
The agent finds it again with `komrade radio list` and `komrade radio show`.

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
- **Mail from me counts as what I say for ordinary work, and is a permission only where it answers a question of that agent.**
  So something that cannot be undone is asked with [`komrade ask`](questions.md), and what brings my answer as mail says which question it answers.
  Any other message of mine is no such yes, and neither is my answer to somebody else.
  An agent that drops its token [counts as me](../architecture/agents.md#who-asks): that is known, and accepted.
- **A permission that the agent CLI itself asks for stays in its terminal.**
  No mail takes its place.
- **No acknowledgements, no thanks, no "on it".**
  A message that only says that another was received is not sent.
- **Reply to what is asked, and only that**, in its safehouse.
- **Ask another agent, then end the turn.**
  The reply [wakes](#who-is-woken) whoever asked.
  When it can do nothing without the reply, it waits for a moment with `komrade radio send --wait --timeout`.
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
  The skill has the command for each, and `komrade ask` refuses a question that says too little.

## Requests that can be sent twice

`send`, `reply` and `check` carry a request ID, which the sender chooses.
`mark` has none: marking the same twice is the same as once.
What the hooks ask has none either: a `take-delivery` that comes late or twice is answered with nothing.

- **The same request again gives the same answer, and does nothing else.**
  A `send` that is sent twice, because the first answer was lost, keeps one message and answers both with its ID.
  That holds also when the recipient is gone since, a [limit](#limits) is reached, or something else cannot be read: what was sent before is looked at first.
  When that cannot be read itself, or when the message could not be kept, the answer says that it may have been sent.
  A disk that fails does not say how far it came, and the same request finds out.
- **A request belongs to the session, not to its address.**
  A session that is renamed between two tries sends once.
- **Its type is `RequestId`.**
  It is in `komrade_kernel`, because review keeps the request of the [stamps](reviewing.md#sending-stamps) that it hands out.
- **The same request ID with other content is refused.**
  The address counts as it was typed, or in full: a short form that means another session by now is still the same request.
- **A sender never retries with a new request ID.**
  That would send the message twice.
  The CLI and the skills keep the request ID of a send until it is answered.

## Limits

| Limit | Value | Reason |
|---|---|---|
| Messages in a safehouse | 200 | It ends two agents that go on answering each other. |
| What is unread in a mailbox, but in mine | 500 messages | Whoever is written to does not read any more, and who writes has to know. |
| What a session sends | 60 messages in 10 minutes | A loop is stopped, and a coordinator with ten workers is not. |
| The text of one `check` | 24,000 characters as they are printed, and at least one message | An agent CLI keeps about 30,000 of what a command prints. What it drops counts as read, so a line break counts with the `> ` after it, and what JSON writes longer counts as it is written. |
| One message in a `check` | 8,000 characters of its body, counted in the same way, and how long it is | One long message leaves room for the others, and `read` has all of it. |

- **A reply of an agent is held by them as any message is.**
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
| `reply` | Sends a message in reply to one, in its safehouse: to whoever wrote that, or to whom the caller's own message went. It is a note. | Any address that received the message, or sent it. I reply to every message. |
| `check` | Hands over the unread mail of the caller's own mailbox, and marks it read. | Any address, for its own mailbox. |
| `wait-for-mail` | Waits until there is unread mail for the caller, or a reply to a message of theirs, for 20 seconds at most, and changes nothing. | Any address, for its own mailbox. |
| `take-delivery` | Hands an agent its unread mail as it works, or says as its turn ends which messages wait and from whom, and says that it went on after what it was handed before. A hook of a turn that was held already says the second alone. | The agent of a session, through its hooks. |
| `delivery-printed` | Says that what was handed over was printed for the agent. | The same. |
| `wait-to-wake` | Waits until the agent does nothing and has mail that is [worth a turn](#who-is-woken), for 20 seconds at most, or says that another one waits for it since. It hands over nothing. | The same. |
| `safehouses` | Lists the safehouses of the caller, newest first, with their read state. For me it says how the last message begins, and it lists those with a message in a [scope](#listening) too. | Any address, for its own. I list any. |
| `read` | Gives one safehouse, as far as the caller took part in it. | Any address in it. |
| `messages` | Gives the messages of a [scope](#listening) one after the other, 100 at once at most, and changes nothing. | Me. |
| `mark` | Marks a safehouse read in my own mailbox, up to the position of a message, or single messages by their IDs, or unread. A request with some of both is refused. | Me. |

### Waiting for mail

A command can [wait](../cli.md#the-walkie-talkie) for mail, or for a reply to the message that it sends.

- **A wait takes nothing.**
  It says that mail is there, and a `check` hands it over.
  So nothing is lost with a command that was stopped, or whose agent went on.
- **Whoever waits asks again** when the 20 seconds are over, and when the daemon starts again.
  The daemon keeps nothing of it.
- **A message has only those look again whose mail it is**: whoever it is to, and for a workspace its main session.
  Everybody else who waits goes on waiting, and nobody asks for their addresses.
  A session of which it is not known whose main session it is looks for a message to any workspace.
  Those whose mail it is look also when keeping it failed, because it may be there all the same.
  What an agent does has whoever waits to wake that agent look again, and everybody looks again when the addresses change.
- **A look reads no text.**
  Whoever waits for any mail has nothing read at all while the daemon knows that nothing is unread for them.
  Whoever waits for a reply has the daemon ask each time which messages reply to that one.
  A text is read when it is handed over.
- **Whoever waits for a reply is handed the replies to that message alone.**
  The other mail stays unread, and how much there is of it is said.
  A reply that another command of the same session took meanwhile is handed over all the same.
- **Mail that cannot be read ends a wait too**, because it is there, and more waiting does not mend it.
  For whoever waits for a reply, that is a reply, or a later message to them in that safehouse of which nobody can say any more whether it is one.
  Any other damaged message there ends no wait.
  A wait for a reply also ends when nobody can reply, because it cannot be read who sent or received your message.
  A reply that came before is handed over still.
  Mail that cannot be read now, or addresses that are not known now, end none: the daemon is asked again.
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
- **Listening marks nothing.**

### The text around a message

`komrade radio check` and `show` print a message in one form, for me and for an agent.

- **Every line that somebody else wrote starts with `> `**, the subject too.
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
  That a text is from me is no proof, because an agent can drop its token: before anything else that cannot be undone the agent asks me itself, with `komrade ask --final`, or in its terminal when I am there.
  A list says the same above its subjects.
- **It states facts and gives no orders.**
- **What nobody sees and a model reads is taken out of a text when it is sent**, with what moves a cursor or turns the direction of writing.
  That is every character that Unicode has shown as nothing, but for the few that change how the characters around them look:
  the flags of England, Scotland and Wales, one variation selector after an ideograph, which says how a name is written, one selector after an emoji, and one joiner between two characters that it joins, or after a letter of the Arabic script or of one of India, also at the end of a word.
  Never does a run of them stay.
  A subject in which there is nothing to see is refused as empty.
- **So a text can still hold something that nobody sees**, a little of it at each character that may have one: which of the 240 selectors an ideograph has says as much as a byte.
  A text of many ideographs, emoji or such letters has room for a hidden one, and that is not prevented.
- **A joiner in front of a word is taken out**, also where a script writes one there.

### Mail that cannot be read

A message may be damaged where it is kept, or written in a way that this komrade does not know.

- **It is named, and never left out in silence.**
  A `check` names the first ten and counts the others that it came to, and each stays unread.
  Only [`mark`](#read-and-unread) has one be read.
- **It holds up none of the messages after it.**
- **It keeps nobody from replying**, to another message there or to the damaged one itself: a reply reads no text.
  Only when it cannot be read who sent or received a message, no reply to it can be sent.
- **No other message is sent into its safehouse.**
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
It says how much I did not read, which safehouses there are, and which of them cannot be read.
A message itself is not in it.
For the safehouse that is open, HQ follows the [subject](../architecture/control-plane.md) `messages` with that safehouse as its [scope](#listening), and asks for each message that it misses.

## What the journal records

The [journal](journal.md) records that mail moved, and never what it said.

| Entry | Holds | Stated by |
|---|---|---|
| A message was sent | Its ID, from, to, type and safehouse. | The side of the sender. |
| A message was delivered | Its ID, and the address it reached. | The side of the recipient. |

The subject and the body of a message are in no entry.
A Komrade can have a [trigger](komrades.md#triggers) on these entries, and still reads the message only from its own mailbox.

## Asking across machines

`claude@komrade/fix-inbox` works on the `devbox` and asks `yuri` something, whose home is the `minipc`.
The hub of `komrade` is the `laptop`.

```mermaid
sequenceDiagram
  participant W as claude@komrade/fix-inbox<br/>on devbox
  participant D as devbox daemon
  participant H as laptop<br/>hub of komrade
  participant M as minipc<br/>home of yuri
  participant Y as yuri
  W->>D: komrade radio send, then ends its turn
  D->>H: send, as claude@komrade/fix-inbox
  H->>H: keeps the message, opens a safehouse
  H-->>D: sent, with its ID
  H->>M: hands the message over
  M->>M: keeps it in the mailbox of yuri
  M-->>H: has it
  M->>Y: wakes yuri with it
  Y->>M: komrade radio reply
  M->>M: keeps the reply
  M->>H: hands the reply over, again until confirmed
  H->>H: keeps it in the mailbox of the session
  H-->>M: has it
  H->>D: the session is idle: deliver
  D->>W: wakes the agent with the reply
```

## Aggregates

Mail is three aggregates on each side that keeps it.
They are kept in the [archive](reviewing.md#the-archive) of the daemon that keeps them, by one store, `MailStore`: one request changes a message, the book and a mailbox, and all of it is kept or nothing.
Nothing is ever removed.

### Mailbox

| | |
|---|---|
| **Root** | `Mailbox` |
| **Identifier** | Its `Holder`, on the daemon that keeps it: me, a session by its ID, or a workspace by its address and when it was placed. |
| **Entities** | An `Entry` for each message to it that is unread. |
| **Value objects** | `Holder`, `MessageId`, `SafehouseId`, who wrote each entry, its position among all that the daemon kept, whether it wakes an idle agent, and what the last eight `check` requests were handed. |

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
- It has a message, and each one after the first is in the same safehouse because it says so, or because it replies to one there.
- A message is in one safehouse.
- A request ID of a session, or of mine, gives one message, always the same one.
- A `done` and an `escalation` about a dispatch name a dispatch of that factory.

### Mail book

| | |
|---|---|
| **Root** | `MailBook` |
| **Identifier** | None: a daemon has one. |
| **Entities** | None. |
| **Value objects** | The mark of the daemon, drawn once, and the number of the last message that was kept: what each `MessageId` is made from. |

Invariant: a number names one message, so the next one is after every other.

### What is no aggregate

| Thing | Why |
|---|---|
| What one request changes, `MailChanges` | It is what the store is asked to write over several roots, all of it or nothing. |
| What I did not read | It is worked out from every mailbox of `tom` when HQ asks. |
| The delivery of a message | It is a decision over the status of the recipient, which is live state, and the received entry. |
| Where an address lives | It is read from the [fleet directory](fleet.md#the-fleet-directory). |

## What is built

Mail between the sessions and the workspaces of one daemon and me: the feature `walkie-talkie`, and `komrade radio send`, `reply`, `check`, `list`, `show` and `listen`.
[Step B2](../plan.md#b2-mail) says what comes next.
An agent that works is handed its mail by its hooks, at a tool boundary and with my prompt, and is told at the end of a turn that some waits.

| Part | Today |
|---|---|
| `send` | A note to a session, to a workspace or to me, and an escalation to a session or a workspace, in a new safehouse or in one that the sender is in. |
| `check` | Whole, for a session and for me. |
| `safehouses` | Whole. I also list those of any other address: the mail of everybody who had it, and all that whoever has it now holds. An address that is gone still has its mail. By a scope, such as a workspace, I list each safehouse with a message in it, and what is unread there is what is unread for me. |
| `read` | Whole. I read every safehouse, because every address of this daemon is mine. |
| The live state | My own mailbox: how much is unread, and each safehouse with something unread, with the 50 newest of the others, by their subjects and the first 200 characters of their last message. It is worked out again after a request that changed something of it, and when the addresses change. A session that follows it is refused. HQ shows it as [the list of the Walkie Talkie](hq.md#the-safehouses-in-a-list). |
| Mail to a workspace | Whole: its [main session](sessions.md#session) gets it, the one that I named, or else the first one there that an agent ran in. |
| `reply` | Whole. |
| `wait-for-mail` | Whole, as `--wait` of `send` and `check`. |
| `messages`, and its stream | Whole, as `komrade radio listen`, and in HQ as the messages of [the safehouse that is open](hq.md#reading-a-safehouse). |
| `mark` | As read. As unread again is not there. HQ asks for it when I [read a safehouse](hq.md#reading-a-safehouse). |
| The skills | Whole for what is built of mail. |
| A session that is renamed | Whole: its mail follows it, and the next session with its old name has none of it. |
| `take-delivery`, `delivery-printed`, `wait-to-wake` | Whole, for Claude Code. |
| Mail between machines, Komrades | Not there. |

## Decided and open

Decided:

- The Walkie Talkie is the mail of orchestration, and a safehouse is a thread.
- Addresses are stable names, never random handles.
- A factory's hub keeps the mail of its sessions and workspaces, and a Komrade's home keeps the Komrade's.
- A message between machines is handed over until the other side has it.
- Mail is kept first, then delivered, and never lost.
- Nothing is typed into my own shell, and mail to a session with no agent waits until one starts there.
- I am an address, and what is written to me shows in HQ.
- The Walkie Talkie only sends messages, and what an agent asks me is one of [the questions](questions.md).

Open:

- Proposed: the agent's own send-message tool is caught by a hook, which hands the message to the Walkie Talkie: [the agent's own send-message tool](../open-questions.md#the-agents-own-send-message-tool).
- Proposed: daemons speak the control plane to each other over the mesh, which carries mail between machines: [the control plane over the mesh](../open-questions.md#the-control-plane-over-the-mesh).
