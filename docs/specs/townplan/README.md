# Town plan

The town plan splits komrade into districts.
Each district owns a set of concepts and a clear responsibility.
Districts talk to each other through narrow, named contracts.

## Map

```mermaid
flowchart TB
  subgraph surfaces["Desktop app"]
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
    GH["GitHub<br/>gh · webhooks (later)"]
  end

  KE["Shared kernel<br/>Repository · SessionId"]

  DA -->|operations| CP
  CP -->|live stream| DA
  CP -->|carries| RV
  CP -.->|carries, later| FL
  FL -->|checkouts| RV
  GH -->|feed · content| RV
  RV -.->|actions, later| GH
  HO -->|mounts| RV
  HO -->|runs| FL
  HO -->|hosts| CP
  RV --- KE
  FL --- KE
```

## Districts

| District | Type | Owns | Responsibility |
|---|---|---|---|
| [Review](../domains/pull-requests.md) | Core | Pull request, Stack, Checkout, Local change, Inbox, Feed, [Mark, Content, Diff, Thread, Draft review](../domains/reviewing.md) | Knows every pull request that concerns me, how they stack, what I read and reviewed, and what is new since. |
| [Desktop app](../domains/desktop.md) | Core | Selection, Panel, Focus mode, Command palette, Keymap, Setting, Recently opened | Shows review and takes my keys. It holds what I look at, and nothing about pull requests that review does not tell it. |
| [Fleet](../domains/fleet.md) | Supporting | Machine, Mesh, Session, Worktree, Project, Overview, Fleet view | Runs sessions in tmux, in worktrees, on any number of machines, and says where each one is. See [sessions, machines and the mesh](../architecture/fleet.md). |
| [Control plane](../architecture/control-plane.md) | Generic | Feature, Operation, Answer, Live stream, Snapshot, Change, Revision, Run, Follower | Carries operations and live state between a daemon and its clients, the same way for every feature. |
| [Daemon](../architecture/README.md#the-daemon-hosts) | Generic | Composition root, Mount, Service, Health | Runs on every machine, builds each feature from its parts and hosts the control plane. |
| GitHub | Generic | The `gh` CLI, the webhook (later) | Is where pull requests live. Everything of it stays behind [adapters](#github-sits-behind-an-anti-corruption-layer). |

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

The fleet knows nothing of review.
It never asks GitHub for a pull request, and nothing in it changes when review changes.

### Review reads a checkout through git

A checkout without a pull request has a [local change](../domains/pull-requests.md#local-change), and only its worktree holds it.
Review asks for it through a second contract of its own, and an adapter fills it by reading the worktree with git.
The adapter runs on the machine of the worktree, in the daemon there.
It tells review what a branch changes against its base, and nothing about git: review gets a summary and patches.

The fleet is not asked: a machine does not drive git for its sessions, and the session picker's checks of a worktree stay what they are.

### The repository is the shared kernel

A worktree on a devbox and a pull request on GitHub are about the same thing when they name the same repository and the same branch.
The repository is therefore an identifier of its own: `github.com/cruxy-eu/komrade`, and never a path.
The fleet says it for every worktree, and review says it for every pull request.
A change to how a repository is named affects both, so it changes deliberately and rarely.

### GitHub sits behind an anti-corruption layer

Review speaks in pull requests, stacks and content.
An adapter translates: it runs `gh`, reads what it prints and hands review its own types.
No type of review names `gh`, a JSON key of GitHub or an HTTP status.

Pull requests arrive through one contract, the [feed](../domains/pull-requests.md#the-feed).
Polling fills it first, and webhooks fill it later.
Swapping one for the other changes one line where the daemon is built, and nothing in review, the control plane or the app.

The heavy data of one pull request, and later what I write to GitHub, go through two other contracts.
They stay on `gh` when the feed moves to webhooks.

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

### The desktop app holds no domain state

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
- **Unread is not unreviewed.**
  A pull request is read when I saw where it stands.
  It is reviewed up to the commit at which I finished a review.
  The first decides the dot in the inbox, and the second decides what the diff shows as new.
- **The feed is not the cache.**
  The feed brings pull requests, and review keeps them.
  A feed that polls and a feed that listens fill the same state.
- **The overview's pull request is not review's.**
  The session picker shows the pull request of a worktree from the daemon's overview, which asks `gh` in that worktree.
  Review asks GitHub on its own, by repository.
  The two live side by side, and neither reads the other.
- **The inbox is not a notification list.**
  It is computed from the pull requests and my checkouts, and GitHub's notifications play no part.
- **Review is not on every machine.**
  It runs where I sit: in the daemon that the app talks to.
  A session on another machine reaches it as a checkout.
- **The app is not the only client.**
  Everything the app can do is an operation, so the CLI and a test can do it too.
