# Open questions

The first part lists the decisions that are still open, each with a recommendation where there is one.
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

Tom decided since that an item of the inbox is a session or a worktree of mine, with its stack under it.
So a change below mine is listed under my row, with its position in the stack, where a forge delivered its pull request.
On 2026-12-07 he decided that a change with no checkout has an item too: one that is listed in the stack of an item is listed there and nowhere else, and one that is in no such stack is listed [in the group of its repository](domains/changes.md#a-change-with-no-checkout).
A change below mine has a read state like any other, so "never unread" no longer holds for it.
GitHub's feed brings the pull requests that concern me alone, so one below mine that someone else opened is not known.

#### Where `fetch_ahead` is set

Review fetches the heads of a few unread changes ahead of time, 10 until someone sets it: that is [settled](#by-tom).
Where is that number set?

Two places are on the table, and neither is chosen:

- **In `[review]` of the global configuration**, as `review.fetch_ahead`, next to `review.pull_request_limit`.
  The daemon reads it when it starts and hands it to review, which decides how many heads it asks its clones for.
  [The data-flow page](review-data-flow.html) recommended this, in its choice G.
- **With the git clones**, as a setting of [review's own clones](domains/changes.md#reviews-own-clone).
  Review then names the unread heads, the one that changed last first, and the clones fetch as many as their setting says.
  Tom leaned to this one.

It only matters at [step 19](plan.md#19-fetching-ahead), which builds fetching ahead, and no step before it waits for the answer.
Until then the specs call the setting `fetch_ahead`, and name no table for it.

#### Waking the overview for local heads

Following the inbox does not wake the daemon's overview: that is [settled](#by-tom), from the data-flow page.
It was settled before a local head meant anything.
Since 2026-12-07 a change has a [local head](domains/changes.md#heads), which its source states when the overview says that its data changed, and the [order of the list](domains/hq.md#the-inbox-list) hangs on the same statements.
An agent's commit does not wake the overview, and the overview rests while nothing reads it.
So with HQ open and no session picker, an agent's commit shows late: its item stays read, and stays where it is in the list, until something reads the overview.

Should following the inbox wake the overview, or keep it awake?

No recommendation is written yet.
[The page on changes and items](changes-and-items.html) marks it as worth asking again, and nothing in steps 29, 17 and 30 waits for the answer: they are as current as the overview, and the inbox says as of when.

#### The session of a pull request

Settled: the sessions are attached to the row of their worktree.
The daemon states the worktrees and sessions that its overview knows as [rows](domains/changes.md#what-the-sessions-state), and review follows that source.
With [the sessions feature](plan.md#24-the-sessions-feature) the fleet states them, and `T` opens the session.
Nothing reads the git state of a worktree for it.

#### Where the convention for agents is written

An agent is followed through a draft pull request: it opens one when it starts, and pushes as it goes.
Where does an agent learn that?

**Recommendation: in the instructions each repository gives its agents, such as its `AGENTS.md`, and nowhere in komrade's code.**
komrade shows a draft like any pull request, and needs nothing else.
An agent that does not follow it is not in the inbox until it opens a pull request.

#### What others wrote on a forge

A pull request can have comments and reviews of other people, written on the forge.
komrade writes none there.

**Recommendation: show them in the timeline of the overview, as the forge's, and never in the diff.**
They are part of what a forge knows, like the description.
Threads in the diff are komrade's own, so the two are never mixed up, and nothing has to be answered on a forge.

#### Pull requests from forks

A pull request from a fork has its head branch in another repository, so no base in this one names it, and its branch can have the name of one of mine.

**Recommendation: leave it out until it is needed.**
The repositories here are worked on with branches, not forks.
Its diff would be no problem: a forge keeps the head of every pull request in the repository it merges into.
What is open is how it is named, since a change is a repository and a branch.

#### Syntax highlighting

Which highlighter colours the code, and where does it run?

**Recommendation: the highlighter of `gpui-component`, in the view of `komrade_hq_change`.**
Colouring is drawing, not a decision, so it needs no place in the state.
It is looked at again if a large split diff becomes slow.

#### Rebinding keys

Can I change which key runs a command?

**Recommendation: not in the first versions.**
A keymap is data of its feature, in the words of `komrade_hq_shell`, so a file can replace it later without a change to a command.

### About reviews

These belong to milestone 2.

#### Opening a session from the app

`T` opens the session of a change.
What does that do: bring the terminal with its tmux session to the front, open a new terminal window, or show a terminal inside the app?

**Recommendation: ask the fleet to switch my tmux client to the session, as the picker does, and no terminal in the app.**
The session is a tmux session, and tmux is where I work with it.
A session on another machine opens as `komrade attach` will open it.
The decision is due with [step 25](plan.md#25-sessions-in-the-app).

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

Later, sessions and factories are [declared once for the fleet](architecture/fleet.md#the-declared-fleet-a-sketch).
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

Tom has not decided, and nothing before the declared fleet depends on it.

#### Events across machines

The [event bus](architecture/events.md) is inside one daemon.
Factories can run on other machines than the one I review on, and a factory has to hear the verdicts of its changes.
So one thing a feature says must reach another machine.

**Recommendation: no bus between machines; a verdict crosses the mesh as a kept fact that is handed over until it has arrived.**
An event that was missed is gone, and a verdict must not be missed: a machine can be off when I finish a review.
A verdict is a finished review, and finished reviews are kept.
So the daemon I review on hands a factory's machine the finished reviews of that factory's changes, and remembers how far that machine has confirmed.
Which factory owns a change, and on which machine it runs, is in the [declared state](architecture/fleet.md#the-declared-fleet-a-sketch) of the fleet.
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

#### A bot for GitHub's webhooks

GitHub's adapter asks, because komrade uses no webhook of GitHub.
Tom: "Maybe later I will create a bot that listens to webhooks, but right now let's not."

**Recommendation: nothing now.**
Such a bot would fill the same contract as the adapter that asks, so review would not change.

#### Forgejo's webhooks and a laptop

A Forgejo at home sends its webhooks straight to the daemon.
A laptop sleeps and leaves the house, and a delivery sent then is lost.

**Recommendation: straight to the daemon, healed by asking when HQ starts to follow and when I press refresh.**
A small receiver at home that is always on would lose none, and is worth building only if this bites.
It is due with [step 28](plan.md#28-forgejo).

## Settled

### By the epic

| Decision | Spec |
|---|---|
| Sessions and worktrees come from the daemon. | [Fleet](domains/fleet.md) |
| Pull requests reach the app through review, behind one contract that is a stream. GitHub's adapter fills it by asking, and no webhook of GitHub is used: see [by Tom](#by-tom). | [The feed](domains/changes.md#the-feed), filled by the adapter of each [forge](domains/changes.md#forges) |
| The daemon hosts the control plane and mounts review. | [The daemon hosts](architecture/README.md#the-daemon-hosts) |
| The sidebar works like the session picker, with every pull request that concerns me and their stacks. | [Inbox](domains/changes.md#inbox), [the inbox list](domains/hq.md#the-inbox-list) |
| Shared `komrade_control_*` crates, and one `api`, `server` and `client` group per feature. | [Crate layout](architecture/crates.md) |
| Mockup version 2 with the command palette, and a native gpui diff. | [HQ](domains/hq.md) |

### By Tom

These were put to Tom while the specs were written, or came from him.

| Decision | Reason | Spec |
|---|---|---|
| Review computes the inbox, not the app. | The join is logic, so it belongs in a sans-IO crate, and one stream then brings rows that are complete. | [Review is downstream of the forges](townplan/README.md#review-is-downstream-of-the-forges) |
| Every daemon mounts review, and review asks a forge only while someone follows its stream. | A daemon nobody follows costs nothing. | [The fleet](architecture/README.md#the-fleet) |
| The control plane is served on the daemon's Unix socket alone. | The TCP listener has no authentication. | [Over the network](architecture/control-plane.md#over-the-network) |
| The session picker is not changed. Pull requests stay in the session overview as they are, and the picker, the menu bar item's switch for polling GitHub and the cache of `komrade-github` keep working unchanged. | Tom: "do not change the session picker!!" Two lookups side by side are accepted. | [Worktrees, projects and the overview](architecture/fleet.md#worktrees-projects-and-the-overview) |
| The agent software factory waits. Its crates stay in the repository, `komrade-agent`, `komrade-issue` and `komrade-workflow` among them, and nothing in this design builds on them. | Tom: "any agent software factory crate is not relevant yet, but everything around sessions in tmux is." | [The agent software factory](README.md#future-the-agent-software-factory) |
| `komrade-console` and `komrade-tmux-layout` are dropped. | The desktop app is the UI, and nothing applies a layout. | [Dropped](architecture/crates.md#dropped) |
| Today's `komrade-api-*` does not move onto the control plane. The sessions feature stands next to it. | The session picker reads through it, and the picker is not changed. | [Sessions, later](architecture/control-plane.md#sessions-later) |
| The inbox is generic: groups of rows, each with a name, a title and optional attachments, which a source states. It shows what the session picker shows, under projects: a session or a worktree, its pull request, and its stack under it. A pull request makes no row of a group. Things get into the inbox as a stream of sets that can be taken twice, and nothing is loaded ad hoc. Nothing new scans, and nothing reads the git state of a worktree. This replaces "the inbox is built from pull requests alone". Tom revised the last part on 2026-12-04, for commits alone: see the row on a branch with no pull request, below. He revised "a pull request makes no row of a group" on 2026-12-07: see the row on a change with no checkout, below. | Tom decided: "I just want to see for each session the pull requests/stacks/worktrees", "has to be idempotent", "for the love of god keep it flexible. The inbox screen should be able to be built without actual data, so the source maps it to inbox things", "it should be possible to add rows without this extra data". | [Inbox](domains/changes.md#inbox), [where review gets its data](architecture/sources.md#1-the-inbox-is-generic) |
| An agent is followed through a draft pull request, which it opens when it starts and pushes to as it goes. | Tom decided. It is a convention of the agent. | [Where review gets its data](architecture/sources.md#following-an-agent) |
| Inside komrade everything is a stream: a feed hands review what changed, and the control plane streams it to HQ. | Tom decided. | [The feed](domains/changes.md#the-feed), [the control plane](architecture/control-plane.md#live-stream) |
| No webhook of GitHub is used. GitHub's adapter asks, behind the same contract. | Tom decided. "Maybe later I will create a bot that listens to webhooks, but right now let's not." | [GitHub's feed](domains/changes.md#githubs-feed) |
| A Forgejo at home may push: its webhooks reach the daemon on the home network. | Tom decided. | [Forgejo's feed](domains/changes.md#forgejos-feed) |
| Work happens only while someone looks: the inbox while it is followed, and one pull request while its review screen is open. | Tom: "it doesn't need to happen all the time, only when I am reviewing". | [Work only while someone looks](architecture/sources.md#3-work-only-while-someone-looks) |
| A diff works without the internet: the head of a pull request is fetched into a clone on the machine, once. That clone is review's own: see the row on review's clones, below. | Tom decided. | [Review's own clone](domains/changes.md#reviews-own-clone) |
| Nothing polls, and nothing runs at an interval. `review.checkout_interval`, `review.local_change_interval` and `review.poll_interval` are gone. | Tom: "I don't want polling/intervals.. only streams". | [Where review gets its data](architecture/sources.md#where-a-clock-is-involved) |
| Review is generic over forges. One adapter for each kind of forge: GitHub's asks, and Forgejo's is told. A repository's forge follows from its remote. | Tom will run a Forgejo in his homelab next to GitHub. | [Forges](domains/changes.md#forges) |
| A forge is detected from the host of a repository's `origin` remote. `github.com` is GitHub and needs no configuration. Any other forge is named once, by host, with its kind and its token, in the global `~/.config/komrade/config.toml`, and never in a repository's `.komrade.toml`. A host that is neither has no forge, and its repositories work from git alone. | Tom: "just have it in my global config and detect from the remote. GitHub is from github.com, that does not even need to be configured, and Forgejo will be something on my home network / cruxy.eu domain." | [Forge](domains/fleet.md#forge) |
| GitHub is reached through `komrade-github` alone. | Tom: "github goes via komrade_github crate, not gh". | [Every forge sits behind its own adapter](townplan/README.md#every-forge-sits-behind-its-own-adapter) |
| `komrade-github` keeps reaching GitHub through the `gh` CLI. What the adapter needs is added next to what the crate has. | Review cannot tell how the crate reaches GitHub, and the overview that the session picker reads goes through the same code, which is not to change. | [Existing crates](architecture/crates.md#sessions-in-tmux-and-what-they-stand-on) |
| komrade is the source of truth for reviews. Every review lives in komrade, on a change with or without a pull request, and none is posted to a forge. Agents now, and the factory later, act on komrade's reviews. | Tom: "I am doing reviews in our own komrade review thing and the agentic software factory will work based on my reviews in komrade, not the ones in GitHub." | [Reviews](domains/reviewing.md#reviews) |
| komrade works when a forge cannot be reached: what it last said is kept and shown as old, every head that was fetched has its diff, and marks and reviews are komrade's own. The Forgejo at home needs no internet. | Tom: "We should not depend on GitHub. GitHub can go down, so I want things to work offline on my own network/fleet." | [Change](domains/changes.md#change), [without the internet](architecture/README.md#without-the-internet) |
| Looking comes first: the inbox, the diff, the overview, the stacks and what is new since my last look are milestone 1. Review feedback is milestone 2. | Tom: "Review feedback is not high priority yet. I want the inbox + code diff/overview/changes/stacks first, so basically to see what the sessions have changed." | [Milestones](plan.md#milestones) |
| Features are decoupled and react to each other through events. Each feature states its events, and the composition root wires the bus. | Tom: "event driven architecture: I want things to be decoupled and able to react to each other. The composition root wires up the event bus." | [Events](architecture/events.md) |
| The mesh stays exactly as it is. | Tom's relay already runs on his home network, so the fleet at home needs no internet today. The specs had proposed to move the relay and add local discovery. | [Without the internet](architecture/fleet.md#without-the-internet) |
| Reviews, and later issues, belong to the machine the factory runs on; for now that is the daemon the app talks to. With several factories this is [open again](#where-reviews-live-with-several-factories). One workspace context defines all the stores, as in gaslightmq, and the first implementation is SQLite. No store is copied between daemons. | Tom: "factories/orchestrators will run on a certain machine, so reviews/issues belong there I think? Should we have a shared workspace context which defines all the stores, just like gaslightmq? For now it does not matter much yet; it can be stored in a sqlite for now." The specs had proposed that every daemon keeps the whole review store and syncs it. | [The workspace](domains/reviewing.md#the-workspace) |
| There is one workspace context for all stores. When the factory comes back, its stores of issues and counters become stores of `WorkspaceContext`, and `komrade-store-sqlite` is folded into `komrade_workspace_sqlite`: one SQLite database and one crate. Until then review does not build on `komrade-store-sqlite`. | That crate stands on `komrade-issue`, `komrade-workflow`, `komrade-counter` and kibernetika, which stay out of review's path, and issues and reviews belong on the same machine. No step of the plan does it, since the factory is out of scope. | [The workspace context](architecture/crates.md#the-workspace-context) |
| Merging is an optional action of a forge, in step 26. | Approved as proposed. | [Forges](domains/changes.md#forges) |
| The fleet is declared: factories, with the machine each runs on, and sessions, with where they run, are declared once for the whole fleet and never in a file on a machine. A factory names its machine and its sessions run there; my own sessions can be placed on any machine. | Tom: "I do want to say: this factory runs on this machine, so its sessions go there. But my own sessions can get spread across machines. Sort of like Kubernetes." "I don't want the factory config to live on the daemon machine." | [The declared fleet, a sketch](architecture/fleet.md#the-declared-fleet-a-sketch) |
| tmux stays the runtime: every session is a tmux session in a real worktree that I can attach to. Containers, sandboxes and a Kubernetes cluster are no goals. | Tom: "I want to keep my tmux." | [The declared fleet, a sketch](architecture/fleet.md#the-declared-fleet-a-sketch) |
| The fleet model is recorded as a sketch and not designed in full; the work now is the control plane with reviews. | Tom: "okay, I guess we can stop here now and just focus on the control plane with the reviews." | [The declared fleet, a sketch](architecture/fleet.md#the-declared-fleet-a-sketch) |
| The two kibernetika crates are for the fleet's controllers, one loop for each daemon, and are no part of the factory's bucket. | Tom decided. | [Existing crates](architecture/crates.md#sessions-in-tmux-and-what-they-stand-on) |
| There can be several factories. Each has its own issues, workflows, orchestrator and agents, and runs on one machine; a change belongs to one factory at most. | Tom: "There can be multiple factories." | [Factories](domains/factory.md) |
| Events carry what makes sense for each, and the bus is in memory for now, behind a seam that a Redis or a Kafka can fill later. | Tom: "Just start simple for now, let the events carry what makes sense. It does not need to be perfect yet." | [The bus](architecture/events.md#the-bus) |
| HQ says which change it looks at by following the live stream of that change, and the content of the change arrives on that stream. No operation says that a review opened or closed. | LGTM on [the data-flow page](review-data-flow.html), 2026-12-04: choice A. A stream that ends cannot stay open by mistake, and content is never asked for. | [Subject streams](architecture/control-plane.md#subject-streams) |
| Selecting a row is looking at it. A change that gets its first follower has GitHub asked one round, unless one runs, and its head fetched when review's clone does not have it. | LGTM on [the data-flow page](review-data-flow.html), 2026-12-04: choice B. What I open is as GitHub has it at that moment, and a round that runs is not asked twice. | [The review screen](plan.md#the-review-screen-from-step-11-on), [GitHub's feed](domains/changes.md#githubs-feed) |
| Review fetches ahead: the heads of a few unread changes, 10 until someone sets it, on a delivery, while the inbox is followed. Where that number is set is [open](#where-fetch_ahead-is-set). | LGTM on [the data-flow page](review-data-flow.html), 2026-12-04: choice C. An unread change opens at once, also without the internet. | [Content](domains/reviewing.md#content), [step 19](plan.md#19-fetching-ahead) |
| A diff is read in a bare clone that review keeps itself, one for each repository, in komrade's data directory, and never in a clone I work in. | LGTM on [the data-flow page](review-data-flow.html), 2026-12-04: choice D. It works without the internet, for any repository, and writes into nothing of mine. | [Review's own clone](domains/changes.md#reviews-own-clone) |
| A branch with no pull request shows its diff: the commits that the clone on this machine has, fetched into review's own clone when I select its row and when I refresh, against the base that its row states. This revises "nothing reads the git state of a worktree" and "what is not pushed is not seen": review reads commits, in the git directory of a clone, when I look. It reads no working tree and writes nothing into a clone of mine. As settled then, such a change was never unread, and a pull request took over once there was one: Tom revised both on 2026-12-07, see the rows on the heads of a change and on the follow of a change, below. | LGTM on [the data-flow page](review-data-flow.html), 2026-12-04: choice E. It is the only way a repository that no forge knows shows a diff. | [A branch with no pull request](domains/changes.md#a-branch-with-no-pull-request), [step 22](plan.md#22-a-branch-with-no-pull-request) |
| GitHub is asked on events alone, with no timer: when HQ opens, when its window comes to the front, when a change gets its first follower and when I refresh. What it said goes stale in between, and the inbox says as of when. | LGTM on [the data-flow page](review-data-flow.html), 2026-12-04: choice F. It is "only while I look", and one that asks at an interval or is told fits behind the same contract later. | [GitHub's feed](domains/changes.md#githubs-feed) |
| `review.pull_request_limit` is set in `[review]` of the global configuration, which the daemon reads when it starts. HQ does not know it. Where `fetch_ahead` is set is [open](#where-fetch_ahead-is-set). | LGTM on [the data-flow page](review-data-flow.html), 2026-12-04: choice G. The daemon does the work, so the daemon holds the number. | [Configuration](architecture/README.md#configuration) |
| Following the inbox does not wake the daemon's overview. The rows of the sessions are as current as the overview, and the inbox says as of when. Local heads and the order of the list hang on the overview since 2026-12-07, so this is [worth asking again](#waking-the-overview-for-local-heads). | LGTM on [the data-flow page](review-data-flow.html), 2026-12-04: choice H. A session that tells the daemon that it started can wake the same stream later. | [The sources of the inbox](domains/changes.md#the-sources-of-the-inbox) |
| The pull requests that ask for my review are the ones that name me, and not the ones that name a team I am in. | LGTM on [the data-flow page](review-data-flow.html), 2026-12-04: choice I. A team request is for whoever takes it. | [GitHub's feed](domains/changes.md#githubs-feed) |
| The last delivery of each forge is kept in the workspace, and the next run of the daemon starts from it. The rows of a source are not kept: a source states them again. | LGTM on [the data-flow page](review-data-flow.html), 2026-12-04: choice J. With GitHub down, the inbox is what GitHub last said. | [The feed](domains/changes.md#the-feed), [step 16](plan.md#16-the-workspace-and-what-the-forges-last-said) |
| Read and unread are kept by review, and new commits alone make a change unread. What others write on a forge and a check that turns red do not. | LGTM on [the data-flow page](review-data-flow.html), 2026-12-04: choice K. It works with no forge, and a forge's notifications say nothing of what I did myself. | [Read mark](domains/reviewing.md#read-mark) |
| Review knows changes, and no rows. A change is known while a checkout has its branch, or a forge has an open pull request of it. The inbox maps changes and checkouts to items, and a checkout is still mapped to an item by its source. Rows, groups and `RowId` are words of the inbox alone. This revises "a change is known while a row of the inbox names its branch". | Tom decided, 2026-12-07, on [the page on changes and items](changes-and-items.html): decision 1. Review is about changes, and the inbox is one way to show them. | [Change](domains/changes.md#change), [inbox](domains/changes.md#inbox) |
| The read mark is on the change, and decides read and unread. Unread is worked out, and never kept. | Tom decided, 2026-12-07: decision 2. Choice K of the data-flow page stands: review owns the mark. | [Read mark](domains/reviewing.md#read-mark) |
| A change has a local head, a pushed head, or both: the commit that a checkout on this machine has its branch at, and the head of its pull request. So a branch with no pull request can be unread. The source of checkouts states the head commit of each branch, read in the git directory of the clone. This revises "a change with no pull request is never unread" and "a change has one head". | Tom decided, 2026-12-07: decision 3. An agent that commits and pushes nothing is seen. | [Heads](domains/changes.md#heads) |
| Each item of the inbox has one read state, with a count of what is new when that is known, and knows nothing of heads. HQ says which head counts, here or pushed, as a parameter of its follow of the inbox, and the back end works the state out against it. | Tom decided, 2026-12-07: decision 4. One state for each item, and no pair. | [Read state](domains/changes.md#read-state), [the live state of the inbox](architecture/control-plane.md#the-live-state-of-the-inbox) |
| Read state belongs to what is behind an item, so a later kind of item brings its own. On the wire it is one field of the item, `state`, directly on it, with `new` beside it: no object wraps it, and it is no attachment. An attachment is a thing: a worktree, a session, a branch, a pull request, the place in a stack. | Tom, 2026-12-07: "unread is not a kind. Keep branch, pull request, worktree as kind, but put the seen and unseen state separately." Decision 5. | [The live state of the inbox](architecture/control-plane.md#the-live-state-of-the-inbox) |
| The events of the read mark are `ChangeRead` and `ChangeMarkedUnread`, and a head that moves on, the local one too, is `ChangeMoved`. No event names a row. | Tom decided, 2026-12-07: decision 6. Events are in the language of reviewing. | [The events of review](architecture/events.md#the-events-of-review) |
| Hiding what is stale is a time-based filter under HQ's Display options, "Changed in". It is a preference of the view, as local or pushed is, and no rule of review or of the inbox. | Tom, 2026-12-07: "I want to hide the ones that haven't changed recently", and "I guess I should have a time based filter under Display options." Decision 7. | [Display options](domains/hq.md#display-options) |
| The inbox is a sans-IO crate of its own, `komrade_review_inbox`, in review's group. Review's server owns both, and hands each event of review to the inbox before the bus gets it. | Approved on [the page on changes and items](changes-and-items.html), 2026-12-07, as recommended: choice A. The compiler keeps a row out of review, and HQ reads the same stream. An inbox that is a feature of its own can wait for a second domain with items. | [Inbox](domains/changes.md#inbox), [an event inside a feature](architecture/events.md#an-event-inside-a-feature) |
| A source states its rows once, and the statement is read twice: the inbox's crate reads the branches out of it, the server hands those to review, and then the rows to the inbox. | Approved, 2026-12-07, as recommended: choice B. One moment for both, so no item points at a change that review has not heard of. The sessions feature replaces the source later. | [What the sessions state](domains/changes.md#what-the-sessions-state) |
| A change with no checkout is listed in the group that holds a checkout of its repository, and in a group named after its repository when there is none. One that is in the stack of an item is listed there, and nowhere else. This revises "a pull request makes no row of a group". | Approved, 2026-12-07, as recommended: choice C. I look for work by its project, and a pull request is work on that project whether I have a worktree of it or not. | [A change with no checkout](domains/changes.md#a-change-with-no-checkout) |
| Taking a mark back has its own event, in one pattern: `ChangeMarkedUnread`, `ChangeMarkedUnseen`, `FileMarkedUnviewed`. | Approved, 2026-12-07, as recommended: choice D. Undo sends each of those operations, and an event for one half of a pair is a trap. | [The events of review](architecture/events.md#the-events-of-review) |
| An event says that, and the inbox reads the rest through a view of review that only reads. So that nothing an item shows changes without an event, review also says `BaseChanged`, `ForgeStatusChanged` and `HeadFetched`, and the events that move an item carry when. | Approved, 2026-12-07, as recommended: choice E. | [An event inside a feature](architecture/events.md#an-event-inside-a-feature) |
| A finished review is one event, `ChangeReviewed`, with the verdict in it. This takes the place of `ChangeApproved`, `ChangesRequested` and `ChangeCommented`. | Approved, 2026-12-07, as recommended: choice F. A finished review is one fact, and the root can match on its verdict. | [Verdicts](architecture/events.md#verdicts) |
| `komrade_hq_change` keeps naming the row whose change it shows. | Approved, 2026-12-07, as recommended: choice G. It also shows an item that has no change, and it is the app's own state. | [The app as features](domains/hq.md#the-app-as-features) |
| The follow of a change carries the same choice of head as the follow of the inbox, so the screen shows the head that the dot counted. The option starts on what is pushed. This revises "a pull request takes over once there is one". | Approved, 2026-12-07, as recommended: choice H. The option is one thing, said the same way twice, and one mark is enough. | [The live state of a change](architecture/control-plane.md#the-live-state-of-a-change) |
| `ChangeMoved` says which head moved as a field: local or pushed, with its commit and when. | Approved, 2026-12-07, as recommended: choice I. A listener that does not care matches once, and a third kind of head is a value. | [The events of review](architecture/events.md#the-events-of-review) |
| HQ follows the inbox as a subject of review, named by the head that counts: `unread=pushed` or `unread=local`. No operation sets the choice, and the control plane gains nothing. | Approved, 2026-12-07, as recommended: choice J. Review works only for a choice that someone follows, and two windows can differ. | [The live state of the inbox](architecture/control-plane.md#the-live-state-of-the-inbox) |
| The last activity of an item is one moment on the item, `changed_at`, which the inbox writes: the newest of the moments that count, of the item and everything under it. | Approved, 2026-12-07, as recommended: choice K. One item, one read state, one moment: the back end works out, and HQ shows. | [The last activity of an item](domains/changes.md#the-last-activity-of-an-item) |
| The list is ordered by last activity, the newest first: in a group, and the groups by their newest item. This takes the place of "groups come in the order I worked". | Tom, 2026-12-07: "The ones I am working on right now should be more on the top." Approved as recommended: choice L. | [The inbox list](domains/hq.md#the-inbox-list) |
| Commits here, pushes and what a forge says of a pull request, what happens in a session and my reviews count as activity. My reading does not. | Approved, 2026-12-07, as recommended: choice M. The list would move under me while I go through it. | [The last activity of an item](domains/changes.md#the-last-activity-of-an-item) |
| The time filter narrows `Unread` as it narrows `All`: an unread item is left out like any other. | Approved, 2026-12-07, as recommended: choice N. The stale items would otherwise stay where I see them first. | [Display options](domains/hq.md#display-options) |
| The button of Display options is lit while it leaves something out, and one last line of the list says how many items are not shown, why, and how many of them are unread. Enter on it widens the window one step. A search looks past the time filter. | Approved, 2026-12-07, as recommended: choice O. | [Display options](domains/hq.md#display-options) |
| "Changed in" stays in HQ, and is no parameter of the follow: the back end sends every item with its `changed_at`. It starts on the last week. | Approved, 2026-12-07, as recommended: choice P. A window needs only a clock, and the back end has none. | [Display options](domains/hq.md#display-options) |

### By these specs

Each of these is a call that was left to the design.
The spec gives the reason.

| Decision | Spec |
|---|---|
| A worktree and a pull request are joined by repository and branch, never by a path. | [Repository](domains/fleet.md#repository) |
| A change is a branch of a repository, known from a checkout or from its pull request. | [Change](domains/changes.md#change) |
| A stack is built from the bases of pull requests. | [Stack](domains/changes.md#stack) |
| A delivery of a feed is every pull request that concerns me on one forge, and review names no repository to a forge. | [The feed](domains/changes.md#the-feed) |
| The inbox groups by repository, under the name of the project. | [Groups](domains/changes.md#groups) |
| Marks are review's own, and are kept under the change: a repository and a branch, and never a row, a worktree or a pull request. The seen mark names the commits I saw, which review's clone keeps, so "new since my last look" needs no forge, and no diff is kept for a mark. | [Marks](domains/reviewing.md#marks) |
| The review screen is about the change that the selected row names. A row that names no branch shows itself, and nothing is followed, fetched or marked for it. | [The review screen](plan.md#the-review-screen-from-step-11-on) |
| A thread is placed on a new diff by the text of its lines, and is outdated when they are gone. | [Where a thread sits](domains/reviewing.md#where-a-thread-sits) |
| Review hears nothing of sessions. In milestone 2 the fleet states its sessions as an event, and the daemon routes it to review as stated branches and to the inbox as items. | [Events](architecture/events.md) |
| A change of the live stream is one repository's whole part of the inbox. | [The live state of review](architecture/control-plane.md#the-live-state-of-review) |
| The control plane stays on one machine, and daemons use the mesh. | [The control plane stays on one machine](townplan/README.md#the-control-plane-stays-on-one-machine) |
| Wire types are the `api` crate's own. | [Principles](architecture/crates.md#principles) |
| What the app decides is sans-IO: each feature of it is a crate that is sans-IO without its view, such as `komrade_hq_inbox`. | [The app is features and a root](architecture/crates.md#the-app-is-features-and-a-root) |
| `docs/architecture.md` is folded into these specs and deleted. | [What became of it](architecture/README.md#what-became-of-docsarchitecturemd) |
| The mockups stay at `docs/specs/pr-review-v1.html` and `docs/specs/pr-review-v2.html`, where the epic links to them. | [Related material](README.md#related-material) |
