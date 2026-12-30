# Fleet

The fleet is my machines, under one trust list.
Every machine runs a komrade daemon, and every machine holds a copy of the small fleet directory: which machines exist, which factories there are with their hub, their projects and their Komrades, and which Komrade lives where.

This document describes the district "Fleet": machines, the mesh, trust, the fleet directory, hubs, placement, homes and forges.
What runs on a machine is in [workspaces](workspaces.md) and [sessions](sessions.md).
How the daemon, tmux and the mesh run is in [the daemon, tmux and the mesh](../architecture/fleet.md).

Today the fleet is one machine, and `komrade machine pair|add` already connects more.
The design is for several from the first step: an address names no machine and every factory has a hub, so moving a hub or a workspace to another machine redoes nothing.

```mermaid
flowchart LR
  subgraph laptop["laptop"]
    HQ["HQ · picker · CLI"] --> LD["daemon<br/>home of my clients<br/>hub of komrade"]
  end
  subgraph minipc["minipc"]
    MD["daemon<br/>hub of gmq · home of yuri"]
  end
  subgraph devbox["devbox"]
    DD["daemon<br/>runs what is placed on it"]
  end
  LD <-->|mesh| MD
  LD <-->|mesh| DD
  MD <-->|mesh| DD
  R["iroh relay, at home"] -.- LD
  R -.- MD
  R -.- DD
```

## Machine

A machine is a computer that runs a komrade daemon: a laptop, a desktop, a mini PC, a rented server.

| Field | Meaning | Example |
|---|---|---|
| Name | What I call it. Every other district names a machine by it. | `devbox` |
| Key | The public key of its daemon. It stays inside the mesh. | `ab12…` |
| Labels | Words that [placement](#placement) can ask for. | `always-on`, `linux` |
| Capacity | How many agents may run on it at once. A machine that is full gets nothing more placed on it. | `6` |
| Reachable | Whether it answered when it was last asked, and since when. | |

- **A machine is the only one that knows what runs on it**: its directories, its git worktrees, its tmux sessions, and what each agent is doing.
- **A name is unique in the fleet**, and so is a key.

A daemon has up to three roles, and the fleet directory says which:

| Role | The daemon | Example |
|---|---|---|
| [Hub](#hub) of some factories | Keeps the state of each and is its one writer: its workspaces, its mail, its board, its reviews. | `minipc` is the hub of `gmq`. |
| Machine for what is placed on it | Makes the workspaces bound to it true, runs its sessions, in its workspaces and in plain directories, and reports what it has. | `devbox` runs workspaces of any project. |
| Home of some [Komrades](komrades.md) | Keeps each Komrade's home directory, its memory and its mailbox, and wakes it. | `minipc` is the home of `yuri`. |

Every daemon is a machine for what is placed on it.
A daemon may be a hub of nothing and a home of no Komrade, as `devbox` is.

## Mesh

The mesh is the machines that reach each other, over [iroh](https://iroh.computer).

- **Daemons speak to daemons over the mesh, and to nothing else there.**
  Clients are never on the mesh: a client reaches the daemon of its own machine.
- **The relay is my own, at home.**
  It helps machines find each other and sees only ciphertext.
  Machines at home connect to each other with nothing outside the house involved.
- **The fleet works without the internet.**
  Trust never needed the internet, and neither does reaching a machine on the home network.
  Only a forge on the internet needs it, and a forge is [optional](#forge).
- **A daemon without a relay is local.**
  It has no key and joins no mesh, and its fleet is its own machine.

## The trust list

*Proposed: one trust list for the fleet.*
See [the open question](../open-questions.md#one-trust-list).

- **A machine is paired once, to the fleet.**
  Pairing puts it into the fleet directory, with its key, and every member trusts it from then on.
- **Trust is mutual.**
  Every machine of the fleet may reach every other one.
- **A machine that leaves the fleet is trusted by none.**
  Removing it removes its entry from the directory, and every copy follows.

This replaces one-way trust per pair, where the machine that added another one reached it and not the other way, and each machine kept its own list in `machines.toml`.

## The fleet directory

The fleet directory says who is where.

| It holds | For each |
|---|---|
| Machines | Name, key, labels, capacity, and the [directory](workspaces.md#its-directory) of each project on it, which that machine alone writes. |
| Factories | The factory's [declaration](workspaces.md#factory): its name, its aliases, its hub, and who works its board. |
| Projects | The project's [declaration](workspaces.md#project), with its factory, with its [default set](workspaces.md#the-default-set), whose repositories are the project's too, and with the URL of each repository that I named by one, so that every machine [clones](workspaces.md#cloning-one) from it. |
| Komrades | The Komrade's declaration, with its factory and its home machine. |
| Me | What I am called, in the namespace of the Komrades: [my address](../architecture/addresses.md). |

- **Every machine holds a copy.**
  A daemon reads its own copy to know its roles, and whom to ask about a factory, a project or a Komrade.
  Whoever asks about a project asks the hub of its factory.
- **Any machine may write an entry, and the later write of an entry wins.**
  Copies are settled entry by entry, so two machines that wrote two different entries both keep theirs.
- **My name is my login name**, made a name: `Tom.Verelst` becomes `tom-verelst`, and one that cannot be a name becomes `me`.
  The daemon that makes the directory writes it, and a start saves nothing in a directory that is kept.
  A directory without my name is one that cannot be read: the daemon says so in its log, serves no fleet, and never replaces it.
  What is kept stays, also when the login name is another one later.
  No command changes it yet.
- **It is small and changes rarely.**
  It holds no workspace, no session and no message: those have a hub or a home, and one writer.
- **It is the only state that is merged.**
  Everything else has one writer, so nothing else needs merging.
- **A machine that was off goes on with its copy**, and takes the newer entries when it is back.

## Hub

A hub is the machine a factory's state lives on, and the one writer of that state.

| A hub keeps, of its factory | See |
|---|---|
| The names, placement and specs of the workspaces of its projects | [Workspaces](workspaces.md#what-is-kept-and-what-is-found) |
| Its missions, tasks, dispatches and gates | [Orchestration](orchestration.md) |
| The mailboxes of its sessions, and its safehouses | [Walkie Talkie](walkie-talkie.md) |
| Its reviews and marks, proposed | [Reviewing](reviewing.md#the-archive), and [the open question](../open-questions.md#where-reviews-live) |

- **Every factory has one hub, and a fleet has several.**
  All of its projects have that one, and none of its own.
  Two factories may share a hub, or each have its own.
- **The hub keeps its factory in its [archive](reviewing.md#the-archive).**
- **A hub that is off stops only its own factory's mail and orchestration.**

| When a hub is off | What happens |
|---|---|
| The factory's sessions | Keep running in tmux, where they are. I attach to them as before. |
| Its mail and its board | Wait. Mail to it stays with its sender. |
| A new workspace in one of its projects | Cannot be named or placed until the hub is back. |
| HQ | Shows the factory as it last was, with since when. |
| Other factories | Go on, at their own hubs. |

Every factory's hub is the laptop while the fleet is one machine.
A hub on a machine that stays on lets the laptop sleep while the factory works.

## Placement

A workspace says where it may run, and its hub binds it to one machine.

| A workspace says | The hub binds it to |
|---|---|
| `anywhere` | A machine it picks. The default. |
| A machine, `devbox` | That machine. |
| A label, `always-on` | A machine that carries the label. |

- **The hub binds once.**
  A workspace's worktrees are on its machine, so it never moves.
- **Only a machine that answers and has room is picked.**
  A machine whose capacity is reached gets nothing more.
- **A workspace that names a machine that is off waits** until that machine is back.
- **What picks the machine for `anywhere` is [open](../open-questions.md#what-picks-the-machine)**: room, the clones a machine has, whether it is always on.

Placement is one function of what the machines report, in `komrade_fleet`.

## Home

The **home** of a client is the daemon of the machine the client runs on.

- **A client talks to its home alone**, on the Unix socket of its machine.
  HQ, the picker, the CLI and the menu bar item are such clients.
- **Its home reaches the hubs for it.**
  An operation about a factory, or about a project of it, is passed on to that factory's hub, and the live state of every hub is followed for the client.
  That is the [control plane over the mesh](../architecture/control-plane.md#over-the-mesh), which is proposed: see [the open question](../open-questions.md#the-control-plane-over-the-mesh).
- **The terminal of a session is the exception.**
  Its bytes come from the machine that runs the session, through my home.

The home of a client is not the home of a [Komrade](komrades.md), which is the machine where a Komrade lives.

## Fleet view

The fleet view is what my home shows me: the merge of what every hub and every machine last said, each with since when.

- **Every hub and every machine says its own part.**
  A hub states the projects of its factories and their workspaces, and a machine states what runs on it: its worktrees, and its sessions through the feature `sessions`.
  Nothing is copied between them but what each states.
- **A part that stops answering keeps what it last said, marked as old.**
  A workspace whose machine does not answer is greyed, with since when.
  A factory whose hub does not answer shows as it last was.
- **Machines are hidden in the UI unless I group by them.**
  HQ's sidebar and the picker have one view setting: machines hidden, the default, or grouped by machine.
  With machines hidden, no machine is named on a workspace or on a project.
- **Machines appear where they are the subject**: the Fleet place of HQ, the placement choice when I start a workspace, and the [journal](journal.md).

## Forge

A forge is a place where repositories live, with their pull requests: GitHub, or a Forgejo on the home network.
Its identity is its host: `github.com`, `forgejo.home.lan`.

- **A repository's forge is detected from its remote.**
  The host of its `origin` remote says where it lives, and nothing about a forge is in a repository's `.komrade.toml`.
- **A forge has a kind**, which says how it is spoken to: GitHub, Forgejo.

| The host of the remote | The forge | Configured |
|---|---|---|
| `github.com` | GitHub, through `komrade_github`. | Nowhere. It is built in. |
| A host named in the global configuration | The kind that the configuration says. | Once, by host, with its kind and its token: `[review.forges."<host>"]` in `~/.config/komrade/config.toml`. |
| Any other host | None. The repository works from git alone. | Nowhere. |

- **A forge is optional.**
  It adds pull requests and checks to what review knows from git, and is asked only while I look.
- **A forge that cannot be reached leaves what it said.**
- **No review is ever posted to a forge.**
- **A branch travels between machines through its forge.**
  Each machine keeps its own clones, with its own keys, and fetches what another one pushed.

What a forge can do, and how it is asked, is a matter of [review](changes.md#forges).

## Who talks to whom

| Between | Over | About |
|---|---|---|
| A hub and a machine | The mesh | The hub binds workspaces to the machine. The machine reports what is there: worktrees, sessions and their status. |
| A hub and another hub | The mesh | Mail between sessions of two factories, handed over until the other hub has it. |
| A hub and a Komrade's home | The mesh | Mail to and from the Komrade, and what the Komrade asks of the factory: a task, a dispatch. |
| My machine and every hub | The mesh | The operations I send, and the live state I follow. |
| My machine and every daemon | The mesh | The [journal](journal.md) of each, read from a number. |
| My machine and the machine of a session | The mesh | The terminal of that session, while I attach to it. |
| Any machine and any machine | The mesh | Entries of the fleet directory, as they change. |

- **Machines talk to each other for nothing else.**
  Code goes through the forge.
  A machine learns what runs on another one only through the hubs of the workspaces there.

## What komrade takes from Kubernetes, and what not

komrade takes the model of Kubernetes, through the kibernetika crates, and none of its runtime.

| Taken | In komrade |
|---|---|
| A resource with a spec and a status | A workspace: what should be, and what is. |
| One writer of a status | The machine that runs a workspace writes its status, and nobody else does. |
| Labels | A machine's labels, which placement asks for. |
| A scheduler that binds once | The hub binds a workspace to a machine, and it never moves. |
| A reconcile loop on each node | Each machine compares what is bound to it with what is there, and acts, level-triggered. |
| Finalizers | Removing a workspace waits until its machine has removed what it holds. |

| Not taken | Why |
|---|---|
| Containers and pods | A session is tmux in a real worktree, which I attach to. |
| A cluster with one control plane | Each factory's state has its own hub, and a hub that is off stops only its factory. |
| Nodes | The laptop is no node: it runs a daemon as every machine does, and may sleep. |
| Moving work between machines | A workspace holds uncommitted work on its machine, so it stays there. |

## Aggregates

### The fleet directory

| | |
|---|---|
| **Root** | `FleetDirectory`, in `komrade_fleet`. |
| **Identifier** | The daemon that holds the copy. There is one. |
| **Entities** | A machine entry, by its `MachineName`. A factory entry, by its `FactoryName`, and a project entry, by its `ProjectName`: the [factory](workspaces.md#factory) and the [project](workspaces.md#project) that the workspaces district declares. A Komrade entry, by its `KomradeName`. |
| **Value objects** | My name, a `KomradeName`. The key, labels and capacity of a machine, and the directory of each project on it, the hub of a factory, the factory of a project and of a Komrade, the home of a Komrade, and when each entry was written. |
| **Store** | `DirectoryStore`, in the [archive](reviewing.md#the-archive) of each daemon: one document, read and written whole. |

Invariants:

- A machine's name is there once, and so is its key.
- Every factory names a hub that is a machine of the directory, and every Komrade names a home that is one.
- Every project and every Komrade names a factory of the directory.
- Of two copies of one entry, the later write is kept.
- An entry that was removed stays removed when an older copy of it arrives.

### What the daemon polls

| | |
|---|---|
| **Root** | `PollingChoice`, in `komrade_fleet`. |
| **Identifier** | None: a daemon has one. |
| **Entities** | None. |
| **Value objects** | Whether I told it to stop, and whether it asks GitHub. |
| **Store** | `PollingStore`, in the archive of each daemon: [one row](../architecture/fleet.md#where-that-is-kept), read and written whole. |

Without one, the daemon polls everything.

### What is no aggregate

| Thing | Why |
|---|---|
| Reachable | It is live state: whether a machine answered, worked out again when asked. |
| The report of a machine | It is live state: its machine states it again, and nothing keeps it. |
| The fleet view | It is a merge of what the hubs and the machines last said, worked out again when asked. |
| A binding | It is part of a workspace, kept by its hub: see [the workspace aggregate](workspaces.md#workspace-1). |
| Forge | It is a definition, in the configuration. |

## Decided and open

Decided:

- Machines are abstracted away: placement is automatic, or on a named machine.
- A factory runs on one machine, its hub, and its state lives there, with that of all its projects: a fleet has several hubs.
- Every piece of state has one writer, and only the fleet directory is merged.
- No machine labels in the UI: machines are hidden, or grouped by.
- No Kubernetes: its model, through kibernetika, and none of its runtime.
- One machine first, the fleet last.

Proposed:

- [One trust list for the fleet.](../open-questions.md#one-trust-list)
- [The control plane over the mesh.](../open-questions.md#the-control-plane-over-the-mesh)
- [Reviews and marks at the hub of the factory of the change.](../open-questions.md#where-reviews-live)

Open:

- [What picks the machine for `anywhere`.](../open-questions.md#what-picks-the-machine)
