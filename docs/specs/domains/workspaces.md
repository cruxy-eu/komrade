# Workspaces

A workspace is the core unit of komrade: one directory on one machine for one piece of work.
It is what the inbox lists, what a session lives in, and what an address is built on.
Every workspace belongs to one factory, and no name of it names a machine.

This document describes the district "Workspaces": factories, repositories, workspaces, worktrees, sessions, agents, their status and their addresses.
Where things run, and which machine keeps what, is in [the fleet](fleet.md).
How an agent is started and how its status is learned is in [agents, hooks and status](../architecture/agents.md).

## The model

```mermaid
erDiagram
  FACTORY ||--|{ REPOSITORY : "works on, by URL"
  FACTORY ||--o{ WORKSPACE : "names"
  WORKSPACE ||--|{ WORKTREE : "one per repository"
  WORKTREE }o--|| REPOSITORY : "checks out"
  WORKTREE ||--|{ BRANCH : "carries a stack of"
  WORKSPACE ||--|{ CHANGE : "one per branch and repository"
  WORKSPACE |o--o{ WORKSPACE : "parent of"
  WORKSPACE ||--o{ SESSION : "holds"
  SESSION ||--o| AGENT : "may run"
  WORKSPACE }o--|| MACHINE : "bound to, once"
```

| Concept | Example | Was |
|---|---|---|
| Factory | `komrade` | A project: directories in one machine's configuration. And a separate idea of a factory. |
| Repository | `github.com/cruxy-eu/komrade` | Unchanged. |
| Workspace | `komrade/fix-inbox` | Half of a session: its path and its branch. "Workspace" used to name the stores, now [the archive](reviewing.md#the-archive). |
| Worktree | `~/git/cruxy/komrade-fix-inbox` | Unchanged: git's. |
| Session | `claude@komrade/fix-inbox` | The other half of a session: its tmux session and its prompt, one per worktree. |
| Agent | Claude Code, Opus, a brief | The agent command of a session. |

## Factory

A factory is a name, one or more repositories, its hub, and who works its board.
Everything belongs to one factory, and the inbox groups by it.

| Field | Meaning | Example |
|---|---|---|
| Name | What every workspace of it is named under. | `komrade` |
| Aliases | Other names that find it, in a search and in an address. | `kp` |
| Repositories | The repositories it works on, by URL. | `github.com/cruxy-eu/komrade` |
| Default set | The repositories a new workspace takes when I name none. | All of them, unless it says less. |
| Hub | The machine its state lives on, and the one writer of that state: see [hub](fleet.md#hub). | `minipc` |
| Board worker | Who works its [board](orchestration.md#the-board): nobody, or a [Komrade](komrades.md). | Nobody |

- **A factory is declared once, for the fleet.**
  Its declaration is an entry of the [fleet directory](fleet.md#the-fleet-directory), so every machine knows it.
  No file on one machine defines it.
- **A factory replaces the project.**
  The per-machine `[projects.<name>]`, with its `paths` and `aliases`, is gone.
  A factory names repositories, never directories, so two machines agree on what it holds.
- **A factory is the namespace of its workspaces.**
  Its hub hands out their names, so no two workspaces of one factory share a name.
- **A factory orchestrates by itself only when it says so.**
  With nobody on its board, its tasks wait for me or for a session I start.
- **A factory with several repositories is how komrade works on several repositories at once.**
  There is no other grouping of repositories.

A machine finds the clones it already has of a factory's repositories without a list of directories in its configuration.
How it does is [open](../open-questions.md#finding-the-clones-a-machine-has).

## Repository

A repository is a factory's code on a [forge](fleet.md#forge), the same from every machine.
Its identity is the host, the owner and the name: `github.com/cruxy-eu/komrade`, `forgejo.home.lan/tom/notes`.

- **It is read from the remote of a clone.**
  A worktree's repository is what the URL of its remote `origin` names, whether the URL is written for SSH or for HTTPS.
  Case does not matter, and neither does a `.git` at the end.
  The user and the port in the URL do not either, so an SSH and an HTTPS remote of one repository name the same one.
- **The owner is everything between the host and the name.**
  A forge with nested groups gives an owner of several segments: `gitlab.com/acme/tools/widgets` is owned by `acme/tools`.
- **A path is never a repository.**
  `/Users/tom/git/cruxy/komrade` on the laptop and `/home/tom/src/komrade` on a devbox are two clones of one repository.
- **A clone without a remote has no repository.**
  Its worktrees belong to no factory, so they are no workspace, and name no [change](changes.md#change).

The repository is the [shared kernel](../townplan/README.md#districts) between workspaces and review.

## Workspace

A workspace is one directory on one machine for one piece of work.
Its identity is its factory and its name: `komrade/fix-inbox`.

- **A workspace has one worktree for each repository it touches, and never two of one repository.**
  That worktree may carry a [stack](#a-stack-in-a-workspace) of branches.
- **A workspace exists with or without sessions.**
  Opening a workspace that has none starts a terminal session in it.
- **A workspace is on one machine.**
  It is bound to that machine once, and never moves.
  Work moves between machines as branches, through their forge.

### Its layout on disk

| The workspace touches | Its directory |
|---|---|
| One repository | The worktree itself. |
| Several repositories | A directory that holds one worktree for each, named after its repository: `gmq-docs/fix-links/gmq`, `gmq-docs/fix-links/gmq-docs`. |

- **A session starts in the workspace's directory.**
  In a workspace of several repositories that is the directory above the worktrees, so an agent sees them side by side.
- **The worktrees of one repository share the machine's clone of it**, as git worktrees do.
  A machine that has no clone of a repository makes one when a workspace bound to it needs one.

### Its name

| Rule | Why |
|---|---|
| It is unique in its factory. | The factory and the name are its identity, and its address. |
| It is never reused. | Mail, the journal and old reviews name it, and must not reach a new workspace by mistake. |
| It names no machine. | A workspace is found by what it is for, wherever it runs. |
| Its hub hands it out. | A factory has one writer, so two machines never hand out one name. |

A name is made from the prompt a workspace was started with, as komrade names a branch today: `fix-inbox`.
When it is taken, or was taken once, a number follows: `fix-inbox-2`.

### Placement

A workspace says where it may run, and its hub [binds](fleet.md#placement) it to one machine.

| Placement | Means |
|---|---|
| `anywhere` | The hub picks a machine. The default. |
| A machine | That machine, by its name: `devbox`. |
| A label | A machine that carries it: `always-on`. |

- **A workspace is bound once.**
  Its worktrees and their uncommitted work are on that machine, so it never moves.
- **What picks the machine for `anywhere` is [open](../open-questions.md#what-picks-the-machine).**

### Made by komrade, or adopted

| How | What happens |
|---|---|
| Made | I start a workspace in a factory, with a prompt. Its hub names it and binds it, and its machine makes its worktrees. |
| Adopted | A machine finds a worktree of a factory's repository that I made by hand. It reports it, and the hub names it after its directory and keeps it as a workspace of that factory. |

- **An adopted workspace is a workspace like any other.**
  Its sessions, its changes and its address work the same.
- **Nothing is made again that exists.**
  A worktree that a machine finds is adopted, and never made a second time.

### The primary workspace

The main checkout of a repository, the clone itself, is the **primary workspace** of that repository on its machine: `komrade/main`.

- **It is adopted like every other worktree**, and lists with the rest of its factory.
- **Removing it deletes the clone, `.git` included**, and only once I type its name, as the session picker asks today.

### The parent workspace

A workspace may have a **parent** workspace, in the same factory.

| It is a child because | Example |
|---|---|
| It was stacked on its parent: its base branch is a branch of the parent's stack. | `komrade/inbox-search` on `komrade/fix-inbox` |
| It was dispatched from its parent: a session there started it, for a [dispatch](orchestration.md#dispatch). | A worker's workspace under its coordinator's |

- **A child is shown nested under its parent**, in HQ and in the picker.
- **A parent is never its own descendant.**
- **Removing a parent leaves its children**, which then have none.

### What the hub keeps

The hub of a workspace's factory keeps what I said and what komrade decided about it:

| Field | Meaning |
|---|---|
| Name | Its name in its factory. |
| Title | What it is called in the inbox. It starts as its prompt, shortened, and I may change it. |
| Prompt | What it was started with. Absent for an adopted workspace. |
| Repositories | The repositories it touches, each with the branches of its stack. |
| Placement and binding | What it asked for, and the machine it was bound to. |
| Pinned | Whether I pinned it to the top of its factory. |
| Mission and dispatch | The [mission](orchestration.md#mission) and the [dispatch](orchestration.md#dispatch) that made it, when one did. |
| Parent | Its parent workspace, when it has one. |
| Sessions | Its [sessions](#session), each with its name and what was started in it. |

What is on disk, which branch is checked out and whether a session runs is not kept: see [what is kept and what is found](#what-is-kept-and-what-is-found).

### The life of a workspace

```mermaid
stateDiagram-v2
  [*] --> Asked: I start one, or a dispatch does
  [*] --> Found: a machine finds a worktree
  Asked --> Named: its hub names it
  Found --> Named: its hub names it after its directory
  Named --> Bound: its hub binds it to a machine
  Bound --> Made: that machine makes its worktrees
  Made --> InUse: a session starts, or none yet
  InUse --> Archived: I archive it
  InUse --> Removed: I remove it
  Archived --> Removed: I remove it
  Removed --> [*]
```

| State | Means |
|---|---|
| Asked | A workspace was asked for: its factory, a prompt, its repositories and its placement. |
| Named | Its hub gave it a name. |
| Bound | Its hub chose its machine. That never changes. |
| Made | Its machine made its worktrees, and says so in its status. |
| In use | It is there, with sessions or with none. |
| Archived | Its sessions ended and its worktrees were removed. Its branches stay in the clone, and its record stays at its hub. |
| Removed | Its worktrees, its sessions and its record are gone. Its name stays taken. |

- **Removing or archiving refuses when work would be lost**: a change that is not committed, or commits on no remote.
  It says what would be lost.
  Forced, it goes ahead.
- **A machine that does not answer cannot remove what it holds.**
  The workspace stays as it was, greyed, until its machine is back.

## Worktree

A worktree is git's: one checkout of one repository, inside a workspace.
Its identity is its machine and its path.

| Field | Meaning |
|---|---|
| Path | Where it is on its machine. |
| Repository | The [repository](#repository) of its clone. |
| Branch | What it has checked out. Absent when HEAD is detached. |

- **A worktree is found, never kept.**
  Git and the file system are where it lives, and its machine reads it again when asked.
- **A worktree belongs to one workspace.**
  A worktree of a repository that no factory works on belongs to none, and komrade does not list it.

## A stack in a workspace

A workspace's worktree may carry a **stack** of branches, each based on the one below it, with one checked out at a time.

- **The workspace has one change for each branch of its stack.**
  A layer that is not checked out is still a change, with its own pull request.
- **Review reads each branch from git, in its own clones**, never from the worktree.
  So every layer has its diff, whichever is checked out.
- **The inbox shows the stack under the workspace, as a tree**, as [a stack](changes.md#stack) is drawn today.

A stack can also run across workspaces: a child workspace stacked on a branch of its parent's stack.

| A stack | Is used when |
|---|---|
| Inside one workspace | One session works the layers one after another: it splits its own work, or rebases a layer below it. |
| Across a parent and its children | Several sessions work on layers at the same time, each in a workspace of its own. |

- **Today's worktrees, one for each layer of a stack, are adopted as workspaces.**
  Each becomes a workspace of its own.
  The one whose branch is the base branch of another becomes that one's parent, so the stack shows nested as before.

## Several repositories

A factory may name several repositories: `gmq` works on `github.com/cruxy-eu/gmq` and `github.com/cruxy-eu/gmq-docs`.

- **A workspace takes the repositories I name, or the factory's default set.**
  It never takes one that is not its factory's.
- **Its worktrees share one branch name**, so an agent changes them together and their pull requests are found together.
- **Each repository has its own stack.**
  A layer of the stack is one branch name across the repositories that have it.
- **There is a pull request for each repository and layer**, and so a change for each.

```text
gmq/kafka-4-upgrade
  gmq         kafka-4-upgrade        #212   1/2
              kafka-4-config         #214   2/2
  gmq-docs    kafka-4-upgrade        #31
```

## Session

A session is a tmux session with my shell, in the directory of a workspace.
Its identity is its workspace and its name: `claude@komrade/fix-inbox`.

- **A workspace has several sessions, or none.**
- **A session is always a plain shell.**
  An [agent](#agent) is what may run in it.
  A session with no agent is a terminal of my own, and HQ and the picker call it a terminal.
- **Its name is unique in its workspace, and its hub hands it out.**
  It is the name I gave, or the agent CLI it was started with, `claude` or `codex`, or `terminal`, with a number when it is taken: `claude-2`.
  A Komrade that sits in a workspace has a session under its own name: `yuri`.
- **A session keeps its name when its agent changes.**
  A session started as `terminal` that later runs Claude Code is still `terminal@komrade/fix-inbox`.
- **A workspace has a main session**: the one its dispatch started, or else the first one that an agent ran in, unless I name another.
  It takes the mail addressed to the workspace.
- **It keeps running with nothing attached**, and with no daemon running: tmux holds it.

How a session lives in tmux is in [the daemon, tmux and the mesh](../architecture/fleet.md#tmux).
Proposed: one tmux session for each session, named by its factory, its workspace and its name, `komrade/fix-inbox/claude` (see [the open question](../open-questions.md#one-tmux-session-for-each-session)).

| As a terminal, a session is | Means |
|---|---|
| Live | Its tmux session runs. |
| Down | Its tmux session is gone, and its workspace is there. Opening it starts it again, in the same directory. |
| Gone | Its workspace was archived or removed. |

### What the picker and HQ list

| What there is | Is listed as | Opening it |
|---|---|---|
| A workspace with no session | The workspace, with no session under it. | Starts a terminal session in it, and attaches. |
| A workspace with a terminal | The workspace, with a terminal under it. | Attaches to the terminal. |
| A workspace with an agent | The workspace, with the session under it, its agent and its status. | Attaches to that session. |
| A workspace with several sessions | The workspace, with each session under it. | Attaches to the session I select, or to the last one I used. |
| A tmux session I started by hand in a workspace's directory | A session of that workspace, named as its tmux session is. | Attaches to it. |
| A tmux session of no workspace | Apart, under the workspaces, with a preview of its screen. It is not komrade's. | Attaches to it. |

- **A tmux session that I started by hand in a workspace's directory is a session of that workspace.**
  komrade started no agent in it, so it is a terminal until I start one there with `komrade agent <cli>`.

## Agent

An agent is an agent CLI, such as Claude Code or Codex, with a model and a brief, running in a session.
It is the session's occupant, or the session has none.

- **An agent has hooks and the session's address only when komrade started it.**
  komrade starts it as the first thing of a new session, or when I type `komrade agent <cli>` in a session.
  An agent CLI that I start by hand in my shell is unknown to komrade: the session stays a terminal.
- **When the agent exits, the session stays**, at the shell prompt.
  Its status becomes none, and an agent can be started in it again.
- **An agent is resumed where its CLI can resume.**
  `komrade agent <cli>` in a session whose last agent ran that CLI offers to resume its conversation.
- **Nothing is ever typed into my own shell.**
  Mail to a session with no agent waits until one starts there.

There are no agent definitions: no role and no list of skills.
A worker is an agent CLI, a model and a brief, and its skills come from its repositories and from my setup.

## Status

The status of a session follows its agent.

| Status | Means |
|---|---|
| Working | A turn of its agent runs. |
| Blocked | Its agent cannot go on without me: a permission prompt or a dialog in its terminal. |
| Waiting | Its agent asked a question and waits for the answer: in its terminal, or by mail (`komrade mail ask`). |
| Done | Its agent's turn ended, and I have not looked at the session since. |
| Idle | Its agent's turn ended and I looked, or it started and has had no turn yet. |
| None | No agent runs in it. |

- **A status is live state, and never kept.**
  The machine of the session learns it from the agent's hooks, or from its terminal, and reports it.
  Where each status comes from is in [agents, hooks and status](../architecture/agents.md#status).
- **A session whose machine does not answer shows its last status, greyed**, with since when.

A workspace has a **roll-up** of the statuses of its sessions, which is the dot on its row:

| Roll-up | When one of its sessions is |
|---|---|
| Needs me | Blocked, or waiting on an answer of mine. |
| Done | Done: its turn ended and I have not looked. |
| Working | Working. |
| Quiet | Anything else, or it has no session. |

- **The first that holds is the roll-up**, from the top of the table down.
- **The roll-up is also the default order of the workspaces of a factory**: needs me first, then done, then working, then quiet, pinned ones above all.

## Address

An address names who mail goes to, and who did something in the [journal](journal.md).
It names no machine.

| Form | Example | Names |
|---|---|---|
| A name | `tom`, `yuri` | Me, or a [Komrade](komrades.md). |
| `factory/workspace` | `komrade/fix-inbox` | A workspace. Its mail goes to its [main session](#session). |
| `session@factory/workspace` | `claude@komrade/fix-inbox` | One session in a workspace. |
| `komrade@factory/workspace` | `yuri@komrade/fix-inbox` | The session in which a Komrade sits in a workspace. |

- **The factory is the namespace.**
  Its hub hands out the names of its workspaces and of their sessions, so an address is unique without asking anyone else.
  An alias of a factory works in an address: `kp/fix-inbox` is `komrade/fix-inbox`.

The grammar, where each mailbox lives, how an address is resolved and who a sender is are in [addresses](../architecture/addresses.md).

## What is kept and what is found

The hub of a factory keeps its workspaces as resources, on the model of [kibernetika](fleet.md#what-komrade-takes-from-kubernetes-and-what-not): a spec that says what should be, and a status that says what is.

| Part | Holds | Written by | Kept |
|---|---|---|---|
| Spec | What [the hub keeps](#what-the-hub-keeps): name, title, prompt, repositories, placement, parent, sessions. | The hub, from what I or a session asked. | In the hub's [archive](reviewing.md#the-archive). |
| Binding | The machine it was bound to. | The hub, once. | With the spec. |
| Status | Its directory, each worktree with its checked-out branch, each session live or down with its status, and since when. | Its machine alone. | Never. The hub holds the last one it was sent. |

- **Its machine is the only one that knows what runs on it.**
  tmux, git and the file system are the truth, and the machine reads them again when asked.
- **Its machine makes the spec true.**
  It compares what is bound to it with what is there, and acts: a clone, a worktree per repository, a tmux session, an agent.
  See [the machine reconciles](../architecture/fleet.md#the-machine-reconciles).
- **Found, and never kept**: worktrees, which branch is checked out, whether a tmux session runs, the status of a session, and the tmux sessions of no workspace.

## Aggregates

### Factory

| | |
|---|---|
| **Root** | `Factory`, in `komrade_workspaces`. |
| **Identifier** | Its `FactoryName`. |
| **Entities** | None. |
| **Value objects** | Its aliases, each a `FactoryName`; its repositories, each a `Repository`, and the default set among them; its hub, a `MachineName`; its board worker, nobody or a `KomradeName`. |
| **Store** | The [fleet directory](fleet.md#the-fleet-directory), where it is one entry, saved whole and copied to every machine. |

Invariants:

- It names at least one repository, and its default set is among them.
- A name or an alias belongs to one factory of the fleet.
- It has one hub.

### Workspace

| | |
|---|---|
| **Root** | `Workspace`, in `komrade_workspaces`. |
| **Identifier** | Its `FactoryName` and its `WorkspaceName`. |
| **Entities** | Its sessions, each identified by its `SessionName` in the workspace. |
| **Value objects** | Its title and prompt, its repositories with the branches of each stack, its placement and binding, pinned, its mission and dispatch, its parent, and for each session what was started in it: an agent CLI, a model and a brief, or nothing. |
| **Store** | `WorkspaceStore`, at the hub of its factory, in the archive: load every root of a factory, save one, remove one. |

Invariants:

- It has one worktree for each repository it touches, and never two of one repository.
- Each of its repositories is one of its factory's.
- Its name is unique in its factory, and was never used before.
- It is bound once, and its binding never changes.
- A session's name is there once in it.
- Its parent is in the same factory, and it is not its parent's ancestor.
- A branch of a repository belongs to one workspace of its factory at most.

### What is no aggregate

| Thing | Why |
|---|---|
| Worktree | It is found, not kept: git and the file system are where it lives. |
| The status of a session | It is live state: its machine works it out from hooks and from tmux, and reports it. |
| Repository | It is a value object: two repositories with the same host, owner and name are the same. |
| The roll-up of a workspace | It is worked out from the statuses of its sessions each time. |
| A tmux session of no workspace | It is not komrade's: it is listed, and nothing is kept of it. |

## Decided and open

Decided:

- The workspace is the core unit, and it is addressable.
- A factory is the one concept where there were projects and factories.
- A session is a terminal, and an agent is what may run in it.
  A workspace exists with no session, and opening it starts one.
- A workspace has one worktree for each repository, which may carry a stack, and review reads every layer of it from git.
- A machine never appears in a name.

Proposed:

- [One tmux session for each session.](../open-questions.md#one-tmux-session-for-each-session)

Open:

- [How a machine finds the clones it has.](../open-questions.md#finding-the-clones-a-machine-has)
- [What picks the machine for `anywhere`.](../open-questions.md#what-picks-the-machine)
- [The name of a workspace across hubs.](../open-questions.md#the-name-of-a-workspace-across-hubs)
