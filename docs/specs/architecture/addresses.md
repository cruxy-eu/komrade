# Addresses

An address names someone who can be written to: me, a Komrade, a workspace, or one session in a workspace.
A [free session](../domains/sessions.md#the-free-session), in a plain directory, has no address: nobody can write to it.
It is how the [Walkie Talkie](../domains/walkie-talkie.md) finds a recipient, how [orchestration](../domains/orchestration.md) names a coordinator and a worker, and how the [journal](../domains/journal.md) says who did something.

An address names no machine and no path.
It is the same from every machine of the fleet, and it stays the same for as long as what it names exists.
A random handle that belongs to one process goes stale when that process restarts, and a name does not.

The type is `Address`, in `komrade_kernel`, built from `ProjectName`, `FolderName`, `WorkspaceName`, `SessionName` and `KomradeName`.
The part of it that names a workspace is a `WorkspaceAddress`, which is also the workspace's identity.

## The four forms

| Form | Example | Names |
|---|---|---|
| A name | `tom` | Me: the one person the fleet belongs to. |
| A name | `yuri` | A [Komrade](../domains/komrades.md), at home. |
| `project/workspace` | `komrade/fix-inbox`, `platform/0.19/main` | A [workspace](../domains/workspaces.md#workspace), with the [folders](../domains/workspaces.md#folders) it is in. |
| `session@project/workspace` | `claude@komrade/fix-inbox`, `claude@platform/0.19/main` | One [session](../domains/sessions.md#session) in a workspace. |

```text
address   = person | komrade | workspace | session
person    = name
komrade   = name
workspace = project "/" { folder "/" } workspace-name
session   = name "@" workspace
short     = name "@" workspace-name  ; typed only: a session in a workspace of the sender's project
project   = name                      ; unique in the fleet
folder    = a lowercase letter or a digit, then lowercase letters, digits, hyphens and dots
workspace-name = a lowercase letter or a digit, then lowercase letters, digits and hyphens
name      = a lowercase letter, then lowercase letters, digits and hyphens
```

- **A name with nothing else is me or a Komrade.**
  Both are entries of the [fleet directory](../domains/fleet.md#the-fleet-directory), in one namespace, so a Komrade cannot take my name.
- **The project is the namespace of everything that works in it.**
  A workspace and a session are named inside their project, so two projects can each have a `main`.
- *Assumed*: **the name of a project is unique in the fleet, and an address does not name its factory.**
  Two factories cannot each have a project `docs`, and I see `platform/0.19/main` wherever I look.
  With the factory in front, every address and the name of every tmux session would get one more part, for the rare case of two projects with one name.
  The [fleet directory](../domains/fleet.md#the-fleet-directory) knows the factory of each project.
- **What stands between the project and the last name is folders.**
  `platform/0.19/main` and `platform/0.20/main` are two workspaces of one project.
- **An alias of a project works wherever its name does.**
  `kom/fix-inbox` is `komrade/fix-inbox`.
  The name is what is kept and shown.
- **A branch with a slash, as `fix/offset`, is an address only where a project is called `fix`**, and elsewhere a guess: a command that takes nothing away takes it without a question, one that does asks first, and `rm --force`, which asks nothing, refuses it and names the address.
- **A Komrade in a workspace is a session under its own name.**
  `yuri` is the Komrade at home, and `yuri@komrade/fix-inbox` is the session in which it sits in that workspace.
  They are two addresses with two mailboxes.
  No other session of that workspace may be called `yuri`.

## The short form

A session can be written without its project: `claude@fix-inbox`.

| Typed | By | Means |
|---|---|---|
| `claude@fix-inbox` | A session of the project `komrade` | `claude@komrade/fix-inbox`: a workspace of the sender's own project. |
| `claude@fix-inbox` | Me, in a workspace | The same, in the project of that workspace. |
| `claude@fix-inbox` | Me, in no workspace: in HQ, or in a shell elsewhere | The one workspace of that name, when exactly one project has one. Otherwise it is refused, and the candidates are listed. |
| `claude@main` | A session of `platform/0.19/feat-authz` | `claude@platform/0.19/main`: the folder of the sender is looked in first, and then the whole project, where one workspace alone may have that name. Otherwise it is refused, and the candidates are listed. |
| `claude@.` | Anyone in a workspace | A session of this workspace. |

- **The short form is what is typed, and never what is kept.**
  It is what I and an agent type most, so the skill `mail` teaches it.
  The daemon that takes a message fills in the project and the folders when the message is sent.
  The message, the journal and HQ carry the full address, so a message means the same wherever it is read.
- **It is unambiguous.**
  `name@x` with no slash in `x` is a session in a workspace, and nothing else has an `@`.
- **A workspace has no short form.**
  `fix-inbox` alone would read as a Komrade or as me, so a workspace is `komrade/fix-inbox`, or `.` for the one I am in.
- **A session is never addressed by its name alone.**
  `claude` alone is a name of the fleet directory, or nobody.

## Who hands out a name

| Name | Unique in | Handed out by | Reused |
|---|---|---|---|
| My name, a Komrade's name | The fleet | Mine is my login name on the machine that makes the fleet directory, in lowercase and with a `-` for each character that no name has. A Komrade's is given by whoever declares it, in the fleet directory. | A Komrade's name is free again once the Komrade is removed. |
| A factory's name, and its aliases | The factories of the fleet. It is in no address, so a project or a Komrade may have the same one. | Whoever declares the factory. | No, while the factory exists. |
| A project's name, and its aliases | The projects of the fleet, of every factory. | Whoever declares the project. | No, while the project exists. |
| A workspace's name | Its folder of its project | The hub of its factory, from the prompt or from what I asked for. | Never. A name that was used is retired, so old mail and an old directory never reach a newcomer. Only a clone that was [forgotten with its project](../domains/workspaces.md#removing-a-project) gets its own back, in the same directory. |
| A session's name | Its workspace | The machine of the workspace, when the session starts: the name I gave, or the name of the agent CLI it was started with (`claude`), or `terminal`. A second one of a kind gets a number: `claude-2`. | Not while its workspace lives. |

One writer hands out each name, so no two machines can give the same name to two things.
For a workspace that writer is the hub of the factory of its project, which the fleet directory finds by the name of the project.
For a session it is the machine of its workspace, which the feature `sessions` runs on: a workspace is on one machine, so that machine alone names its sessions.
What happens when two hubs are asked for the same name of one project cannot happen: a project has one factory, and a factory has one hub.
What happens when a factory moves to another hub is [open](../open-questions.md#the-name-of-a-workspace-across-hubs).

A session keeps its name when its agent changes.
A session started as `terminal` that later runs Claude Code is still `terminal@komrade/fix-inbox`: the address is the session's, and never the agent's.

## What an address reaches

| A message to | Reaches | Waits when |
|---|---|---|
| `tom` | Me. It shows in HQ under [`Inbox`](../domains/hq.md#the-inbox-is-a-filter) and in `komrade radio check` when I run it as myself. | Always, until I read it. |
| `yuri` | The Komrade's mailbox. It wakes the Komrade when it has a trigger on mail. | The Komrade works, is paused, or its machine is off. |
| `claude@komrade/fix-inbox` | The mailbox of the session that has this name now, and through it whatever agent runs there. A name that nobody has now reaches nobody, also when a session had it before it was renamed. | No agent runs in the session, or the agent is blocked on a permission, or I am typing in it. |
| `komrade/fix-inbox` | The workspace's main session. | No main session is known there yet. |

- **The main session of a workspace** is the one that I named last, else the one its dispatch started, or else the first one that an agent ran in.
  The one its dispatch started comes with [orchestration](../plan.md#phase-d-orchestration).
  A message to a workspace goes to that one session, and not to every agent in it, so that one question gets one answer.
- **Nothing is ever typed into my own shell.**
  A session with no agent keeps its mail until an agent starts in it.
- **A message is kept before it is delivered**, so waiting loses nothing.
  How it then reaches an agent is in [agents, hooks and status](agents.md#how-mail-reaches-an-agent).
- **There are no groups yet.**
  "Every session of this workspace" and "every idle worker of this mission" are left out until something needs them.

## Where a mailbox lives

Whoever has an address has one mailbox, on one machine, and the address says which.
A session [takes its mailbox along](../domains/walkie-talkie.md#mailbox) when it is renamed.

| Address | Its mailbox is kept by | Found through |
|---|---|---|
| A workspace, a session | The hub of the factory of its project. | The fleet directory: project to factory, and factory to hub. |
| A Komrade | The Komrade's home machine. | The fleet directory: Komrade to home. |
| Me | Nobody alone: a message to me is kept by the machine that keeps its sender's mailbox, and every HQ of mine sees it through the hubs and homes it follows. | My home follows them all. |

So I have no machine that must be on for agents to write to me, and I read my mail from whichever machine I sit at.
My answer is kept by the machine that kept the question.

## How an address is resolved

```mermaid
flowchart TD
  A["An address"] --> Q{"Does it name a project?"}
  Q -->|"no: tom, yuri"| D1["Fleet directory:<br/>me, or the Komrade's home"]
  Q -->|"yes: komrade/fix-inbox"| D2["Fleet directory:<br/>the alias, the factory of the project, then its hub"]
  D1 --> H1["That machine's Walkie Talkie"]
  D2 --> H2["The hub's Walkie Talkie"]
  H2 --> W{"Workspace known?"}
  W -->|no, or retired| R["Refused: no such address"]
  W -->|yes| S["The mailbox of the session,<br/>or of the workspace's main session"]
  S --> M["The machine the workspace is bound to,<br/>for delivery to the agent"]
```

1. The daemon that takes a message reads the address, with no network.
2. The fleet directory, of which every machine holds a copy, says which machine keeps the mailbox.
3. The message is handed to that machine, and again until it confirms it.
   A machine that is off gets it when it is back.
4. That machine knows what the address names today: the session, its workspace, and the machine the workspace is bound to.
   Only this last step names a machine that runs something, and the sender never sees it.

An address that names nothing is refused when the message is sent, with what is unknown: the project, the workspace, the session, or the name.
A message to a workspace that was removed is refused too: its name is retired, and nothing will ever answer there.

## Who a sender is

An address is also who a request comes from, and nobody states their own.

| Who | Proves it with |
|---|---|
| Me | The Unix socket of the daemon, which only my user opens. |
| A session | The token komrade started its agent with, in `KOMRADE_TOKEN`: the ID of the session, signed. The daemon looks up the address that the session has now. |
| A Komrade | The token of the session it runs in. |
| A machine | Its key, on the mesh. It is never the sender of mail: it passes on what a session or I sent. |

- **A session sends as itself, and as nobody else.**
  The `from` of a message is the address of the token it came with.
  An agent cannot write as another session, as a Komrade it is not, or as me.
- **A session learns its address from its environment.**
  `komrade agent` sets `KOMRADE_ADDRESS` when it starts the agent, and `komrade whoami` prints the address that the session has now, also after a rename.
  An agent that I start by hand, outside komrade, has no address and sends no mail.
  Neither has an agent in a free session.

## Addresses elsewhere

| Where | The address is |
|---|---|
| The CLI | Any argument that names a recipient or a session. `.` is the workspace of the directory I am in, so `terminal@.` works. See [the CLI](../cli.md#what-a-command-names). |
| tmux | The name of the tmux session of a session: `komrade/fix-inbox/claude`, the same names in the order tmux sorts well. tmux takes no dot in a name, so a dot is written `_`, which no name of an address holds: `platform/0_19/main/claude`. |
| The journal | The actor of an entry, and its subject. |
| Orchestration | The coordinator of a mission, and the worker of a dispatch. |
| HQ | What a pane's header and a message show, in the mono font. |

## What is left out

| Left out | Why |
|---|---|
| Groups and broadcasts | No use asks for them yet. |
| An address of a machine | A machine runs things and is written to by nobody. |
| An address of a free session | It belongs to no project, and nobody writes to it. |
| An address across fleets | There is one fleet, and one person. |
| The factory | The name of a project is enough. |
| Renaming a workspace | Its name is its identity. Its title can change. |

## Decided and open

Decided:

- An address is a stable name that names no machine.
- A workspace is addressable, and the project and its folders are its namespace.
- A Komrade is addressed by its name alone, though it belongs to a factory.
- A message to a workspace goes to its main session.

Open:

- *Assumed*: [an address does not name the factory](../open-questions.md#what-is-assumed-of-projects), and project names are unique in the fleet.
- [The name of a workspace across hubs.](../open-questions.md#the-name-of-a-workspace-across-hubs)
