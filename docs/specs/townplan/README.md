# Town plan

The town plan splits komrade into districts.
Each district owns a set of concepts and a clear responsibility.
Districts talk to each other through narrow, named contracts.

## Map

```mermaid
flowchart TB
  subgraph surfaces["HQ, the desktop app"]
    DA["Inbox · Strip · Diff · Overview · ⌘K · Settings"]
  end

  subgraph core["Core"]
    RV["Review<br/>pull requests · stacks · local changes · inbox · marks · content"]
  end

  subgraph support["Supporting"]
    FL["Fleet<br/>machines · sessions · worktrees · projects"]
  end

  subgraph generic["Generic"]
    CP["Control plane<br/>features · operations · live streams · revisions"]
    HO["Daemon<br/>composition root · service · health"]
  end

  subgraph forges["Forges"]
    AG["GitHub's adapter<br/>komrade_review_github"]
    AF["Forgejo's adapter (later)<br/>komrade_review_forgejo"]
    KG["komrade-github"]
    GH(["GitHub"])
    FJ(["Forgejo"])
    AG --> KG --> GH
    AF -.-> FJ
  end

  KE["Shared kernel<br/>Repository · SessionId"]

  DA -->|operations| CP
  CP -->|live stream| DA
  CP -->|carries| RV
  CP -.->|carries, later| FL
  FL -->|checkouts| RV
  RV -->|feed · content · reviews| AG
  RV -.->|feed · content · reviews| AF
  HO -->|mounts| RV
  HO -->|runs| FL
  HO -->|hosts| CP
  RV --- KE
  FL --- KE
```

## Districts

| District | Type | Owns | Responsibility |
|---|---|---|---|
| [Review](../domains/pull-requests.md) | Core | Pull request, Stack, Checkout, Local change, Inbox, Feed, [Mark, Content, Diff, Thread, Review, Local review](../domains/reviewing.md) | Knows every pull request and local change that concerns me, how they stack, what I read and reviewed, what is new since, and what I wrote about them. |
| [HQ](../domains/hq.md) | Core | Selection, Panel, Focus mode, Command palette, Keymap, Setting, Recently opened | Shows review and takes my keys. It holds what I look at, and nothing about pull requests that review does not tell it. |
| [Fleet](../domains/fleet.md) | Supporting | Machine, Mesh, Session, Worktree, Project, Overview, Fleet view | Runs sessions in tmux, in worktrees, on any number of machines, and says where each one is. See [sessions, machines and the mesh](../architecture/fleet.md). |
| [Control plane](../architecture/control-plane.md) | Generic | Feature, Operation, Answer, Live stream, Snapshot, Change, Revision, Run, Follower | Carries operations and live state between a daemon and its clients, the same way for every feature. |
| [Daemon](../architecture/README.md#the-daemon-hosts) | Generic | Composition root, Mount, Service, Health | Runs on every machine, builds each feature from its parts and hosts the control plane. |
| [Forges](../domains/pull-requests.md#forges) | Generic | Forge, the adapter of each kind of forge | Are where pull requests live: GitHub now, Forgejo later. Each stays behind [its own adapter](#every-forge-sits-behind-its-own-adapter). |

The core districts are what this design is for.
The supporting district exists already, and serves the core.
The generic districts solve problems that are not specific to reviewing pull requests.

A part marked *later* is future work.
The [plan](../plan.md) says in which step it arrives.

The **shared kernel** is no district.
It holds the two identifiers that more than one district names: the [`Repository`](../domains/fleet.md#repository) and the `SessionId`.

Issues, workflows and the factory are districts of a later komrade, the [agent software factory](../README.md#future-the-agent-software-factory).
This town plan leaves them out: nothing in it needs them.

## Relationships

### Review is downstream of the fleet

Review needs one thing from the fleet: which branches I have checked out, and where.
It asks for it through a contract of its own, the [checkouts](../domains/pull-requests.md#checkout).
A checkout names a repository and a branch, and carries the machine, the worktree and the session as labels.
Review selects pull requests by the repository and the branch, and passes the labels on to whoever shows the inbox.

The fleet knows nothing of review, and nothing in it changes when review changes.

### Review reads a checkout through git

A checkout without a pull request has a [local change](../domains/pull-requests.md#local-change), and only its worktree holds it.
Review asks for it through a second contract of its own, and an adapter fills it by reading the worktree with git.
The adapter runs on the machine of the worktree, in the daemon there.
It tells review what a branch changes against its base, and nothing about git: review gets a summary and patches.

The fleet is not asked: a machine does not drive git for its sessions, and the session picker's checks of a worktree stay what they are.

### The repository is the shared kernel

A worktree on a devbox and a pull request on a forge are about the same thing when they name the same repository and the same branch.
The repository is therefore an identifier of its own: `github.com/cruxy-eu/komrade`, and never a path.
The fleet says it for every worktree, and review says it for every pull request.
A change to how a repository is named affects both, so it changes deliberately and rarely.

### Every forge sits behind its own adapter

Review speaks in pull requests, stacks, content and reviews, in words that are the same for every [forge](../domains/pull-requests.md#forges).
An adapter translates for one kind of forge: it asks the forge, reads what it answers and hands review its own types.
No type of review names a forge, a key of its API or an HTTP status.

| Forge | Adapter | Reaches the forge through |
|---|---|---|
| GitHub | `komrade_review_github` | `komrade-github`, the one crate where GitHub lives. No adapter runs `gh` or calls GitHub itself. |
| Forgejo, later | `komrade_review_forgejo` | Forgejo's API. |

An adapter fills three contracts of review for its forge: the [feed](../domains/pull-requests.md#the-feed) of pull requests, the content of one pull request, and what I write to it.
Whether its feed asks at an interval or listens to webhooks is its own choice, and changing it changes nothing in review, the control plane or the app.

A repository's forge is the host in its name, so review routes by host and never by kind.
Adding a forge is adding an adapter and naming it where the daemon is built.

### A local review never leaves

A review of a pull request goes to the forge of the pull request.
A review of a [local change](../domains/pull-requests.md#local-change) goes nowhere: review keeps it, and no adapter of a forge ever sees it.
That holds when a pull request is opened for the branch later: the [local reviews](../domains/reviewing.md#local-reviews) stay next to it, as history that only I see.

### The control plane carries, and knows nothing

The control plane moves an operation to a feature and the feature's answer back, and it sends the feature's live state to whoever follows it.
It does not know what a pull request is.
A feature brings its own operations, its own errors and its own state, and the control plane treats them all the same.

Review is the first feature.
The fleet becomes the second, when the fleet view is [served on the control plane](../architecture/control-plane.md#sessions-later).

### The daemon mounts, and decides nothing

The daemon's own job is the fleet.
For review, its composition root does three things: it builds review from its parts, it fills review's checkouts from the fleet, and it mounts review on the control plane.
The filling is the one place where the two districts meet.
No review logic lives in the daemon, and no fleet logic lives in review.

### HQ holds no domain state

The app sends operations and follows live streams.
What it holds itself is what I look at: the selected pull request, the open panels, a search, my settings.
It decides nothing about a pull request: whether one is unread, where it sits in its stack and what is new in its diff all come from review.

### Features do not call each other

Review and the fleet never send each other an operation.
Where an action needs both, the app sends two operations: it asks review for the comments of my review, and asks the fleet to send them to a session.
What a feature needs from another one all the time, it gets through a contract of its own that the daemon fills, as review gets its checkouts.

### The control plane stays on one machine

A daemon serves the control plane to the clients of its own machine, and the desktop app is the first.
Daemons talk to each other over the [mesh](../domains/fleet.md#mesh), in the words of `komrade-protocol`.
The two never mix: no client speaks to a daemon over the mesh, and no daemon sends another one an operation.

## Boundaries that matter

- **A pull request is not a session.**
  A pull request exists without any session, and a session exists without a pull request.
  A checkout connects them, for as long as a worktree has the branch checked out.
- **A stack is not a list.**
  A stack is a tree: two pull requests can build on the same one.
- **A project is not a repository.**
  A project is a set of directories on one machine, under a name I chose.
  A repository is the same on every machine.
  The inbox groups by repository, and shows the name of the project where it has one.
- **A local change is not a pull request.**
  It has no number, no checks and no reviews, and it is gone when its pull request appears.
  It is reviewed the same way, because its diff is a diff.
- **A local review is not a draft.**
  A draft waits to be sent to a forge.
  A local review is finished, and stays where it is.
- **A forge is not GitHub.**
  Review's words name no forge, and what only GitHub does stays in GitHub's adapter.
- **Unread is not unreviewed.**
  A pull request is read when I saw where it stands.
  It is reviewed up to the commit at which I finished a review.
  The first decides the dot in the inbox, and the second decides what the diff shows as new.
- **The feed is not the cache.**
  The feed brings pull requests, and review keeps them.
  A feed that polls and a feed that listens fill the same state.
- **The overview's pull request is not review's.**
  The session picker shows the pull request of a worktree from the daemon's overview, which asks `komrade-github` for that worktree.
  Review asks a forge on its own, by repository.
  The two live side by side, and neither reads the other.
- **The inbox is not a notification list.**
  It is computed from the pull requests and my checkouts, and a forge's notifications play no part.
- **Review is not on every machine.**
  It runs where I sit: in the daemon that the app talks to.
  A session on another machine reaches it as a checkout.
- **The app is not the only client.**
  Everything the app can do is an operation, so the CLI and a test can do it too.
