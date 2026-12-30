# Komrades

A Komrade is a persistent persona: an agent with a name, a home with its memory, and triggers that wake it.
Each works in one factory, as its employee, and takes work from mail, from the clock, or from something that happened there.
One can coordinate a mission, or work the board of its factory by itself.

This document says what a Komrade is, what wakes it, and what it may do without me.
The mail it reads is the [Walkie Talkie's](walkie-talkie.md), and the work it hands out is [orchestration's](orchestration.md).

## Komrade

| Field | Meaning | Example |
|---|---|---|
| Name | A `KomradeName`, unique in the fleet. It is the Komrade's [address](workspaces.md#address). | `yuri` |
| Factory | The [factory](workspaces.md#factory) that it belongs to. | `komrade` |
| Home machine | The machine it lives on. | `minipc` |
| Home | A directory on its home machine, with its memory. | `~/.local/share/komrade/komrades/yuri/` |
| Purpose | Who it is and what it does, in its own words: `PURPOSE.md` in its home. | `Works the board of komrade.` |
| Agent CLI | The agent CLI it runs as. | Claude Code |
| Model | The model of that CLI. | `claude-opus-5-5` |
| Permission mode | What its agent may do without asking, in the words of its CLI. | Accept edits |
| Paused | Whether anything may wake it. | No |
| Triggers | What wakes it: see [triggers](#triggers). | |

- **A Komrade belongs to one factory, and can work on all of its projects.**
  Tom: "Factory has Multi-repo Projects and Komrades (employees)".
- **Its name is its address, and names no machine and no factory.**
  So it is unique in the fleet, and anyone in any factory can write to it.
  Mail to `yuri` reaches it wherever it lives.
- **It lives on one machine.**
  The [fleet directory](fleet.md#the-fleet-directory) says which, and that machine's daemon is the one writer of everything about it.
  That need not be the hub of its factory.
  A Komrade works while its home machine is on, so its home is best a machine that stays on, such as the `minipc`.
- **It is declared once, and changed by talking to it or in HQ.**
  `komrade roster add yuri --factory komrade --agent claude --home minipc` declares it; its purpose and its triggers are set in its first wake, or in the place Komrades of HQ.

### Its home session

A Komrade has one session of its own, in its home: its **home session**.
The home is one of the three [places](sessions.md#its-place) of a session, next to a workspace and none.

- **Mail to its name is taken there.**
  Every wake runs in the home session, one after the other.
- **It is a tmux session with my shell, as every session is**, in the home directory.
  Its agent is the Komrade's agent CLI, started by komrade with its hooks and its address, `yuri`.
- **The home is no workspace.**
  It is in no project and holds no worktree, and code work never happens in it.
  Its session is a session like any other of the feature [`sessions`](sessions.md), named and kept by its home machine.
- **I can open it**, in HQ or the picker, and talk to the Komrade there as in any session.
  What I type there is a wake of its own: the Komrade does not take a trigger while I am in a turn with it.

## Triggers

A trigger is what wakes a Komrade.
A Komrade has several.

| Kind | Fires when | Example |
|---|---|---|
| Mail | A message reaches its mailbox: a note, a `done` or an `escalation`. | Always on. |
| Schedule | A time comes round. | Every weekday at 09:00, Europe/Brussels. |
| Journal | An entry of the [journal](journal.md) matches its filter. | A task became ready in `komrade`. A pull request opened in `platform`. |

- **Mail always wakes it**, unless it is paused.
  A note of an agent waits for its next wake, as it does for every agent.
- *Assumed*: **a journal trigger matches what is of its own factory**, and what is of none, such as a machine that stopped answering.
- **A trigger may name a project of its factory.**
  A journal trigger then matches only that project's entries.
  A schedule that names one says so in its brief.
- **A journal trigger is a filter on the journals of the fleet.**
  The journal is [for me alone](journal.md#who-reads-it), so what of an entry may reach a Komrade is open until [step E2](../plan.md#e2-triggers).
  It names a kind of entry, and may name a project, an actor or a subject.
  The home machine reads every journal it needs from the number it last read, so an entry that came while the home machine was off still fires.
- **komrade adds no trigger by itself**, except mail.
  A daily look around, or tidying its memory at night, is a schedule I give it, with a brief that says so.
- **Working a board is a trigger too.**
  A factory that says [`yuri` works its board](#a-komrade-that-works-a-board) gives `yuri` a journal trigger on the tasks that become ready in it.

## Waking and sleeping

A Komrade sleeps until a trigger fires, and then wakes with a brief.

- **A wake is a brief built from what triggered it.**
  It says which trigger fired and when, and holds what came with it: the messages, the journal entries that matched, the project when it names one.
  It never holds the text of a message twice: the Komrade reads its mail with `komrade radio check`.
- **One wake at a time.**
  While a Komrade works, a trigger that fires waits, and the next wake holds everything that waited, in the order it came.
  Two triggers that fired for the same entry are one.
- **It sleeps when its turn ends and nothing waits.**
  Its agent stays idle in the home session, and the next wake is handed to it there.
  An agent that exited is started again in the home session, with the wake as its first brief.
- **A paused Komrade is woken by nothing.**
  Its mail waits in its mailbox, and journal entries are read when it is resumed.
  A schedule that came round while it was paused is not run.
- **While its home machine is off, nothing is lost.**
  Mail waits at the sender's side, and the journal is read from where it was left.
  A schedule that was missed runs once when the machine is back, if it is no more than a few hours late, and not at all after that.
- **Waking is a fact in the journal**: a Komrade woke, with the trigger.

```mermaid
stateDiagram-v2
  [*] --> asleep
  asleep --> awake: a trigger fires
  awake --> awake: a trigger fires, and waits
  awake --> asleep: its turn ends, nothing waits
  awake --> awake: its turn ends, the next wake starts
  asleep --> paused: I pause it
  paused --> asleep: I resume it
```

## A Komrade in a workspace

A Komrade can work in a workspace of any project of its factory, as a session there: `yuri@komrade/fix-inbox`.

- **It is the same persona, in a session of its own.**
  Its agent CLI, its model and its purpose are the Komrade's, and its brief holds a copy of its memory.
- **It runs where the workspace is**, which can be another machine than its home.
- **Mail to `yuri@komrade/fix-inbox` reaches that session, and mail to `yuri` its home session.**
  The two are two agents, and each takes its own mail.
- **It writes no memory.**
  Only the home session writes the memory, so two sessions never write it at once.
  A session in a workspace that learned something worth keeping mails it to `yuri`.

## A Komrade that coordinates

A Komrade can be the coordinator of a [mission](orchestration.md#mission), as any address can.

- **It holds its missions.**
  The `done` and the `escalation` of their workers reach its mailbox, and wake it.
- **Its workers are shown under it**, in the sidebar of HQ and in the picker: each in a workspace of its own, a child of no workspace of mine.
- **It follows the [coordinator's rules](orchestration.md#the-coordinator).**
  It dispatches and ends its turn, never polls, and never steers through a worker's terminal.
- **Its missions are its factory's**, and may have tasks in several projects: this is proposed, see [a mission belongs to one factory](../open-questions.md#a-mission-belongs-to-one-factory).

## A Komrade that works a board

A factory says who [works its board](orchestration.md#who-works-a-board): nobody, or one of its Komrades.

- **When a task becomes ready, that Komrade is woken with it.**
  It dispatches a worker for it, in a workspace of its own in the project of the task, unless the task's mission has a coordinator that does.
- **It answers its workers' questions** that follow from the task and from what I said, and asks me the rest.
- **It retries a failed attempt**, under the breaker.
- **It works that one board**, which holds the tasks of every project of the factory.

## Memory

A Komrade's memory is what it keeps for itself between wakes, in files in its home.

- **It is the Komrade's, and komrade never reads it.**
  komrade does not parse it, index it or show its meaning: HQ shows the files as files.
- **It holds what the Komrade chose to write**: what it learned about the projects it works on, what I told it, what it does next.
  `MEMORY.md` is where it starts, and it may write other files beside it.
- **The brief of every wake names it**, and the skill tells the Komrade to read it first and keep it short.
- **It is not in the archive.**
  It is files on the home machine, which I can read, edit and keep in git myself.

## What a Komrade is not

- **It is no agent definition.**
  komrade has no roles, and no lists of skills to give an agent.
- **Its skills are not its own.**
  They come from the repositories it works in and from my own setup of its agent CLI, as for any agent.
  komrade adds its own few, which teach any agent its CLI: see [the skills](../architecture/agents.md#the-skills).
- **It is not me.**
  It acts as `yuri`, never as `tom`, and the journal says so.

## What it may do without me

| A Komrade may | It always comes to me |
|---|---|
| Read and send mail, as its own address. | A [gate](orchestration.md#gate): only a human resolves one. |
| Make missions and tasks in its factory, on any of its projects, and dispatch them. | A verdict on a change: approve and request changes are mine, in [review](reviewing.md#reviews). |
| Answer a worker's question that its brief and its memory answer. | A question that they do not answer, as a question to `tom`. |
| Retry a failed attempt, under the breaker. | A task that the breaker stopped: only I reopen it. |
| Stop a worker it dispatched. | A permission that its permission mode does not grant: its session is blocked, and waits for me. |
| Write its own memory. | Pausing, resuming and removing it, and changing its home. |

- **What its agent may do on the machine is its permission mode.**
  A Komrade with a narrow mode asks more often, and every ask waits in [`Inbox`](hq.md#the-inbox-is-a-filter) of HQ.
- **A Komrade acts on the access of the machine it runs on**, and of my account there.
  It has no access of its own.

## Aggregates

A store works on a whole root, as everywhere in komrade: see [changes](changes.md#aggregates).

### Komrade

A Komrade is declared in one place, and kept in another.

| | |
|---|---|
| **Root** | `Komrade`, kept by its home machine. |
| **Identifier** | Its `KomradeName`. |
| **Entities** | `Trigger`, by its number within the Komrade. |
| **Value objects** | `KomradeName`, the home machine's `MachineName`, its home directory, the agent CLI, the model, the permission mode, paused or not, a schedule, a journal filter, a project, the wakes that wait, the number it last read of each journal. |
| **Store** | `KomradeStore`, in the archive of its home machine: load every root, save one, remove one. |

Its declaration, its name, its `FactoryName` and its home machine, is an entry of the [fleet directory](fleet.md#the-fleet-directory), and the directory is its own root.

Invariants:

- A name is there once in the fleet.
- A Komrade belongs to one factory.
- A Komrade has one home machine, and only that machine's daemon writes its root.
- One wake runs at a time, and a wake that waits is kept until it ran.
- A trigger names one project at most, of the Komrade's factory.
- Its memory is not in its root.

### What is no aggregate

| Thing | Why |
|---|---|
| Memory | It is the Komrade's own files, which komrade never reads. |
| The home session | It is a [session](sessions.md#aggregates), a root of the feature `sessions`, kept on its home machine. Its status is live state, and tmux is where it lives. |
| A wake | It is a brief, handed to the agent and kept in the root only while it waits. |
| The workers under a Komrade | They are workspaces, whose missions name the Komrade as coordinator. |

## Decided and open

Decided:

- Komrades are persistent personas, and there are no agent definitions: skills matter more than agents.
- A Komrade belongs to one factory and can work on all of its projects.
- A Komrade's home machine keeps it, and is its one writer.
- A factory orchestrates by itself only when it names a Komrade to work its board.
- What always comes to me: gates, verdicts, and permissions a Komrade cannot grant.

Open:

- Proposed: [a mission belongs to one factory](../open-questions.md#a-mission-belongs-to-one-factory), so a Komrade may hold one mission over several projects.
- [What is assumed of projects](../open-questions.md#what-is-assumed-of-projects), which holds what is assumed of a Komrade in its factory.
