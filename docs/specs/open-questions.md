# Open questions

The first part lists the decisions that are still open, each with a recommendation.
The second part lists the decisions that were settled, and the spec that now holds them.

Where a spec had to pick an answer to be written at all, it follows the recommendation and says so.
The questions are sorted by the [milestone](plan.md#milestones) they belong to, and none of a later milestone holds up an earlier one.

## Still open

### For milestone 1: what my sessions changed

#### The changes below mine

Does a stack also list the changes below a session's own, down to the default branch, when I have no session for them?

**Recommendation: yes, the ones on the path down to the root, and no others.**
The strip says `2/4`, and that only means something when the stack is whole.
What a change builds on is what I need to judge it.
They are listed with the reason [below](domains/changes.md#inbox), drawn dimmer, and never unread, so they add no work.
The other children of a change below mine are not listed: they are someone else's branch of the tree.

#### Which repositories review watches

The ones of my sessions, or the configured projects?

**Recommendation: the repositories of my [checkouts](domains/changes.md#checkout).**
A checkout is a session or a worktree, on any machine of the fleet.
A project is a set of directories on one machine: it can hold many clones I never work in, and a devbox need not have the same projects.
A checkout says that I work there, and review needs the checkouts anyway to know which changes are mine.

One cost stays.
A clone with nothing but its `main` worktree is a checkout too, so its repository is watched, and its forge is asked every minute for pull requests that are never mine.
With many clones that is many questions.
When it shows, review tells the feed which watched repositories have no entry in the inbox, and the feed asks those less often.

#### Where read and unread come from

Kept by review, or taken from the notifications of a forge?

**Recommendation: kept by review.**
It has to work with no forge at all.
A forge notifies me of nothing I did myself, and an agent that pushes under my login is me.
A notification is about a conversation, and unread here is about a commit.

#### What makes a change unread

New commits do.
Should what others write on a forge do so too, or a check that turns red?

**Recommendation: commits alone.**
A summary does not say who touched a pull request last, so `updated_at` alone would mark my own actions as news.
A failing check shows on the row already, and should not make a change unread.

#### What others wrote on a forge

A pull request can have comments and reviews of other people, written on the forge.
komrade writes none there.

**Recommendation: show them in the timeline of the overview, as the forge's, and never in the diff.**
They are part of what a forge knows, like the description.
Threads in the diff are komrade's own, so the two are never mixed up, and nothing has to be answered on a forge.

#### Pull requests from forks

A pull request from my fork lives in another repository than the one my worktree names, so review does not join it to its change by [repository and branch](domains/changes.md#checkout).

**Recommendation: leave it out until it is needed.**
The repositories here are worked on with branches, not forks.
The change is listed from git in any case, and only the forge's side is missing.

#### Clones without a remote

A worktree of a clone that has no remote has no [repository](domains/fleet.md#repository), so it is no checkout and has no change.
A clone whose remote is on a host without a forge has one: its changes are listed and shown from git.

**Recommendation: leave clones without any remote out.**
Listing them needs a second kind of group, named after the clone and not after a repository, for a case that has not come up.

#### Syntax highlighting

Which highlighter colours the code, and where does it run?

**Recommendation: the highlighter of `gpui-component`, in `komrade_hq`.**
Colouring is drawing, not a decision, so it needs no place in the state.
It is looked at again if a large split diff becomes slow.

#### Rebinding keys

Can I change which key runs a command?

**Recommendation: not in the first versions.**
The keymap is data of `komrade_hq_state`, so a file can replace it later without a change to a command.

### About reviews

These belong to milestone 2.

#### Opening a session from the app

`T` opens the session of a change.
What does that do: bring the terminal with its tmux session to the front, open a new terminal window, or show a terminal inside the app?

**Recommendation: ask the fleet to switch my tmux client to the session, as the picker does, and no terminal in the app.**
The session is a tmux session, and tmux is where I work with it.
A session on another machine opens as `komrade attach` will open it.
The decision is due with [step 16](plan.md#16-sessions-in-the-app).

#### How a session gets a review

`⇧T` hands a review to the session of a change, as text.
Is that text typed into the session's terminal, or is there something better for an agent to read?

**Recommendation: start with the text, sent as input to the session, and let the agent ask for more later.**
It works with any agent that reads its terminal.
A session that can ask komrade for the reviews of its branch, with files and lines as data, is the factory's way, and can come with it.

#### One review for a whole issue or stack

A review is about one change.
An issue can produce a stack of three changes, and I may want to approve all three at once.

**Recommendation: keep a review about one change, and let one gesture finish several.**
A verdict has to name the state it was given on, and three changes have three states and three diffs.
Threads are anchored to the lines of one change.
What I want is to press approve once: HQ can offer "approve the stack" as one operation that finishes a review on each change of it, all or none.
The factory then hears one verdict for each change, and decides about the issue itself, as it does anyway.
It is a question for when the factory exists.

#### Where reviews live with several factories

There can be several factories, on several machines.
Tom said, with one factory in mind, that reviews and issues belong on the machine the factory runs on.
With several, the reviews of factory A's changes would be on A's machine, those of B's on B's, and those of my own sessions somewhere else.

**Recommendation: my reviews live in the workspace of the daemon I review on, all of them, and a factory's issues live in the workspace of the daemon that hosts it.**
Review then keeps one store, and never has to learn which factory owns a change in order to save a comment.
I can review when a factory's machine cannot be reached.
A factory gets what it acts on handed to it: the verdict, with the review.

The other way, each review kept next to the factory of its change, puts issues and their reviews in one database.
It makes review ask "whose change is this" before it can keep anything, which is the one thing review is not to know, and it leaves the reviews of my own sessions in a third place.

This revises what was settled for one factory, so it wants a decision.
Nothing in the three milestones depends on it: there is one workspace, with the daemon the app talks to, until a factory exists.

### About the fleet

#### Where the declared state lives

Sessions and factories are [declared once for the fleet](architecture/fleet-model.md).
Where is that kept, so that it is there when any one machine is off?

**Recommendation: every daemon keeps all of it, and daemons bring each other up to date over the mesh.**
No machine is special, so the laptop can sleep and a devbox can be shut down.
It needs the home network and nothing else, and I can declare from wherever I am.
Two copies that changed while apart are settled per resource: the later spec holds as a whole, and a status has one writer, the machine that runs the thing.

One machine that is always on is simpler, with one writer and nothing to merge.
It stops everything that looks or declares while that machine is off, and a small fleet has no such machine.

A git repository of declarations gives history and review of every change.
It needs a forge to spread, and it cannot hold status, so it would be a second place next to the first.
It stays possible as a way to write the declarations out and read them back.

This is the largest call in the fleet's design, and it wants a decision before the fleet's steps start.

#### How "anywhere" picks a machine

A session of mine can be placed "anywhere".

**Recommendation: the daemon where I declared it picks once: a machine that answers and has room, then one that has the repository already, then the one with the fewest sessions.**
One daemon decides, so two machines never both take it.
The choice is written into the session and never changes, because the worktree is then on that machine.
A smarter choice, by load or by labels, can take its place behind the same step.

#### Credentials that agents never see

A session today uses the logins of its machine: git, and `gh`.
An agent in that session can read them.

**Recommendation: later, a credential is declared by reference, held by a daemon, and used by the daemon for what needs it.**
Asking a forge is that way already: the daemon asks, and no session does.
Pushing a branch and opening a pull request would become things a session asks its daemon for.
It changes how an agent works with git, so it wants a design of its own, and nothing here depends on it.

#### Whether forges are declared too

A forge other than `github.com` is named in the global configuration of a machine, as decided.
With a declared fleet it could be a resource, declared once like a factory.

**Recommendation: leave it in the global configuration until a second machine asks a forge.**
One machine asks forges today: the one I review on.
When a factory's machine has to, declaring the forge once is the same step as declaring the factory.

#### Whether the feature keeps the name `sessions`

The fleet's feature on the control plane is called `sessions`, in `komrade_sessions_*`, as the epic named it.
It now serves machines and factories too.

**Recommendation: keep the name.**
Sessions are what it is for, and a rename touches the control plane's paths and four crates for nothing a user sees.


These belong to milestone 3.

#### Events across machines

The [event bus](architecture/events.md) is inside one daemon.
Factories can run on other machines than the one I review on, and a factory has to hear the verdicts of its changes.
So one thing a feature says must reach another machine.

**Recommendation: no bus between machines; a verdict crosses the mesh as a kept fact that is handed over until it has arrived.**
An event that was missed is gone, and a verdict must not be missed: a machine can be off when I finish a review.
A verdict is a finished review, and finished reviews are kept.
So the daemon I review on hands a factory's machine the finished reviews of that factory's changes, and remembers how far that machine has confirmed.
Which factory owns a change, and on which machine it runs, is in the [declared state](architecture/fleet-model.md#which-factory-owns-a-change) that every daemon has.
On the other side, the daemon puts each one on its own bus as the verdict event, and its factories never know it came from elsewhere.

Two things follow:

- The daemon I review on must reach the factory's machine, so it must have added it.
- What machines owe each other stays state: what is declared and its status, a diff, a finished review.
  No other event crosses the mesh until a use asks for it.

#### The machine protocol

Daemons speak `komrade-protocol` on the mesh: a few messages, written with postcard.
A machine's report, the diff of a worktree, starting a session and attaching a terminal need requests, streams and raw bytes.
The former architecture document planned irpc for that, with a `-spec`, a `-server` and a `-client` crate.

**Recommendation: decide with the first streamed call, the report of a machine, and keep `komrade-protocol` as the one crate that knows the messages.**
The split between what is said (`komrade-protocol`) and how it travels (`komrade-net`) exists and works.
Whether irpc frames the messages is a detail inside it, and review does not depend on the answer.

### For later

#### How webhooks reach the daemon

GitHub's adapter polls first.
When it listens instead: `gh webhook forward`, a relay, or a GitHub App?

**Recommendation: decide when polling proves too slow, and then a GitHub App with a small relay.**
Polling once a minute is enough, and how a feed knows is inside its adapter so that this can wait.
`gh webhook forward` needs admin rights on each repository and allows one listener per repository, so it does not fit an organisation I do not administer.
A GitHub App is installed once per organisation.
Its webhooks need an address on the internet, and a daemon on a laptop has none: a small relay takes them, and the home daemon connects out to it.
A Forgejo in the homelab reaches a daemon on the same network directly, so its adapter can listen from the start.

## Settled

### By the epic

| Decision | Spec |
|---|---|
| Sessions and worktrees come from the daemon. | [Fleet](domains/fleet.md) |
| Pull requests reach the app through review, by polling first and webhooks later, behind one contract. | [The feed](domains/changes.md#the-feed), now filled by the adapter of each [forge](domains/changes.md#forges) |
| The daemon hosts the control plane and mounts review. | [The daemon hosts](architecture/README.md#the-daemon-hosts) |
| The sidebar works like the session picker, with every pull request of my sessions and the stacks on them. | [Inbox](domains/changes.md#inbox), [the inbox list](domains/hq.md#the-inbox-list) |
| Shared `komrade_control_*` crates, and one `api`, `server` and `client` group per feature. | [Crate layout](architecture/crates.md) |
| Mockup version 2 with the command palette, and a native gpui diff. | [HQ](domains/hq.md) |

### By Tom

These were put to Tom while the specs were written, or came from him.

| Decision | Reason | Spec |
|---|---|---|
| Review computes the inbox, not the app. | The join is logic, so it belongs in a sans-IO crate, and one stream then brings rows that are complete. | [Review is downstream of the fleet](townplan/README.md#review-is-downstream-of-the-fleet) |
| Every daemon mounts review, and review asks a forge only while someone follows its stream. | A daemon nobody follows costs nothing. | [The fleet](architecture/README.md#the-fleet) |
| The control plane is served on the daemon's Unix socket alone. | The TCP listener has no authentication. | [Over the network](architecture/control-plane.md#over-the-network) |
| The session picker is not changed. Pull requests stay in the session overview as they are, and the picker, the menu bar item's switch for polling GitHub and the cache of `komrade-github` keep working unchanged. | Tom: "do not change the session picker!!" Two lookups side by side are accepted. | [Worktrees, projects and the overview](architecture/fleet.md#worktrees-projects-and-the-overview) |
| The agent software factory waits. Its crates stay in the repository, `komrade-agent`, `komrade-issue` and `komrade-workflow` among them, and nothing in this design builds on them. | Tom: "any agent software factory crate is not relevant yet, but everything around sessions in tmux is." | [The agent software factory](README.md#future-the-agent-software-factory) |
| `komrade-console` and `komrade-tmux-layout` are dropped. | The desktop app is the UI, and nothing applies a layout. | [Dropped](architecture/crates.md#dropped) |
| Today's `komrade-api-*` does not move onto the control plane. The sessions feature stands next to it. | The session picker reads through it, and the picker is not changed. | [Sessions, later](architecture/control-plane.md#sessions-later) |
| A checkout is listed with its diff, read through git, whether it has a pull request or not. | Tom: "if there is no PR yet, I should be able to view the diff from a local checkout." | [Change](domains/changes.md#change) |
| Review is generic over forges. One adapter for each kind of forge, which chooses itself whether it polls or listens. A repository's forge follows from its remote. | Tom will run a Forgejo in his homelab next to GitHub. | [Forges](domains/changes.md#forges) |
| A forge is detected from the host of a repository's `origin` remote. `github.com` is GitHub and needs no configuration. Any other forge is named once, by host, with its kind and its token, in the global `~/.config/komrade/config.toml`, and never in a repository's `.komrade.toml`. A host that is neither has no forge, and its repositories work from git alone. | Tom: "just have it in my global config and detect from the remote. GitHub is from github.com, that does not even need to be configured, and Forgejo will be something on my home network / cruxy.eu domain." | [Forge](domains/fleet.md#forge) |
| GitHub is reached through `komrade-github` alone. | Tom: "github goes via komrade_github crate, not gh". | [Every forge sits behind its own adapter](townplan/README.md#every-forge-sits-behind-its-own-adapter) |
| `komrade-github` keeps reaching GitHub through the `gh` CLI. What the adapter needs is added next to what the crate has. | Review cannot tell how the crate reaches GitHub, and the overview that the session picker reads goes through the same code, which is not to change. | [Existing crates](architecture/crates.md#sessions-in-tmux-and-what-they-stand-on) |
| komrade is the source of truth for reviews. Every review lives in komrade, on a change with or without a pull request, and none is posted to a forge. Agents now, and the factory later, act on komrade's reviews. | Tom: "I am doing reviews in our own komrade review thing and the agentic software factory will work based on my reviews in komrade, not the ones in GitHub." | [Reviews](domains/reviewing.md#reviews) |
| A forge is an optional source. Without it, or with it down, everything works from git and komrade's own data, and what it last said is kept and shown as old. | Tom: "We should not depend on GitHub. GitHub can go down, so I want things to work offline on my own network/fleet." | [Change](domains/changes.md#change), [without the internet](architecture/README.md#without-the-internet) |
| Looking comes first: the inbox, the diff, the overview, the stacks and what is new since my last look are milestone 1. Review feedback is milestone 2. | Tom: "Review feedback is not high priority yet. I want the inbox + code diff/overview/changes/stacks first, so basically to see what the sessions have changed." | [Milestones](plan.md#milestones) |
| Features are decoupled and react to each other through events. Each feature states its events, and the composition root wires the bus. | Tom: "event driven architecture: I want things to be decoupled and able to react to each other. The composition root wires up the event bus." | [Events](architecture/events.md) |
| The mesh stays exactly as it is. | Tom's relay already runs on his home network, so the fleet at home needs no internet today. The specs had proposed to move the relay and add local discovery. | [Without the internet](architecture/fleet.md#without-the-internet) |
| Reviews, and later issues, belong to the machine the factory runs on; for now that is the daemon the app talks to. With several factories this is [open again](#where-reviews-live-with-several-factories). One workspace context defines all the stores, as in gaslightmq, and the first implementation is SQLite. No store is copied between daemons. | Tom: "factories/orchestrators will run on a certain machine, so reviews/issues belong there I think? Should we have a shared workspace context which defines all the stores, just like gaslightmq? For now it does not matter much yet; it can be stored in a sqlite for now." The specs had proposed that every daemon keeps the whole review store and syncs it. | [The workspace](domains/reviewing.md#the-workspace) |
| There is one workspace context for all stores. When the factory comes back, its stores of issues and counters become stores of `WorkspaceContext`, and `komrade-store-sqlite` is folded into `komrade_workspace_sqlite`: one SQLite database and one crate. Until then review does not build on `komrade-store-sqlite`. | That crate stands on `komrade-issue`, `komrade-workflow`, `komrade-counter` and kibernetika, which stay out of review's path, and issues and reviews belong on the same machine. No step of the plan does it, since the factory is out of scope. | [The workspace context](architecture/crates.md#the-workspace-context) |
| A change with a checkout shows the checkout's diff, also when its pull request is behind. | Approved as proposed. | [Where a diff comes from](domains/changes.md#where-a-diff-comes-from) |
| Merging is an optional action of a forge, in step 17. | Approved as proposed. | [Forges](domains/changes.md#forges) |
| The fleet is declared: factories, with the machine each runs on, and sessions, with where they run, are declared once for the whole fleet and never in a file on a machine. A factory names its machine and its sessions run there; my own sessions can be placed on any machine. | Tom: "I do want to say: this factory runs on this machine, so its sessions go there. But my own sessions can get spread across machines. Sort of like Kubernetes." "I don't want the factory config to live on the daemon machine." | [The declared fleet](architecture/fleet-model.md) |
| tmux stays the runtime: every session is a tmux session in a real worktree that I can attach to. Containers, sandboxes and a Kubernetes cluster are no goals. | Tom: "I want to keep my tmux." | [tmux stays the runtime](architecture/fleet-model.md#tmux-stays-the-runtime) |
| There can be several factories. Each has its own issues, workflows, orchestrator and agents, and runs on one machine; a change belongs to one factory at most. | Tom: "There can be multiple factories." | [Factories](domains/factory.md) |
| Events carry what makes sense for each, and the bus is in memory for now, behind a seam that a Redis or a Kafka can fill later. | Tom: "Just start simple for now, let the events carry what makes sense. It does not need to be perfect yet." | [The bus](architecture/events.md#the-bus) |

### By these specs

Each of these is a call that was left to the design.
The spec gives the reason.

| Decision | Spec |
|---|---|
| A worktree and a pull request are joined by repository and branch, never by a path. | [Repository](domains/fleet.md#repository) |
| An entry of the inbox is a change: a branch of a repository, known from git, from a forge, or from both. | [Change](domains/changes.md#change) |
| A change counts unpushed commits, uncommitted changes and new files that git does not ignore. Its base is the branch its session was started from, or else the default branch, and the diff is taken from the merge base. | [What git knows](domains/changes.md#what-git-knows) |
| A stack is built from the bases that git found as well as from pull requests, so it exists without a forge. | [Stack](domains/changes.md#stack) |
| The inbox groups by repository, under the name of the project. | [Groups](domains/changes.md#groups) |
| Marks are review's own. The seen mark keeps the diff I saw, so "new since my last look" needs no forge and no old commits. | [Marks](domains/reviewing.md#marks) |
| Uncommitted changes do not make a change unread; new commits do. | [Read mark](domains/reviewing.md#read-mark) |
| A thread is placed on a new diff by the text of its lines, and is outdated when they are gone. | [Where a thread sits](domains/reviewing.md#where-a-thread-sits) |
| The checkouts reach review as an event of the fleet, and no longer as a contract that the daemon fills. | [What it replaces](architecture/events.md#what-it-replaces) |
| A change of the live stream is one repository's whole part of the inbox. | [The live state of review](architecture/control-plane.md#the-live-state-of-review) |
| The control plane stays on one machine, and daemons use the mesh. | [The control plane stays on one machine](townplan/README.md#the-control-plane-stays-on-one-machine) |
| Wire types are the `api` crate's own. | [Principles](architecture/crates.md#principles) |
| What the app decides is a sans-IO crate, `komrade_hq_state`. | [The app is state and a shell](architecture/crates.md#the-app-is-state-and-a-shell) |
| The daemon reads the repository of a clone itself for the checkouts, so the overview and the workspace are not changed. | [The daemon hosts](architecture/README.md#the-daemon-hosts) |
| The diff of a checkout on another machine is read by that machine's daemon and travels over the mesh, in a later step. | [The fleet](architecture/README.md#the-fleet) |
| `docs/architecture.md` is folded into these specs and deleted. | [What became of it](architecture/README.md#what-became-of-docsarchitecturemd) |
| The mockups stay at `docs/specs/pr-review-v1.html` and `docs/specs/pr-review-v2.html`, where the epic links to them. | [Related material](README.md#related-material) |
