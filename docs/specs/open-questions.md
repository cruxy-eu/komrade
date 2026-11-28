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

#### How `komrade-github` reaches GitHub

GitHub's adapter goes through `komrade-github`, and no adapter runs `gh`.
`komrade-github` itself runs the `gh` CLI today, for the overview and the picker too.

**Recommendation: leave that inside `komrade-github`, and change it only for a reason of its own.**
Review cannot tell how the crate reaches GitHub.
`gh` brings the login for free, and the overview that the session picker reads goes through the same code, which is not to change.
If the content needs more than `gh` gives, the crate can speak to GitHub's API next to it.

### About reviews

These belong to milestone 2 and 3.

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

#### How two daemons exchange records

[Every daemon keeps the whole review store](domains/reviewing.md#reviews-in-a-fleet), and two daemons send each other what the other lacks.
How do they know what the other lacks, and when do they ask?

**Recommendation: each daemon numbers the records it writes, and two daemons compare the highest number they have of each machine.**
That is one small message, and the answer is the missing records.
They do it when one reaches the other and every few minutes after, over the connection that the reaching one opened, since trust goes one way.
Records are only added, so nothing is merged by hand, and two records that disagree are settled by their time and then by the name of their machine.
The clocks of my machines are close enough for that: a wrong clock makes a late record lose, and loses no record.

#### Which machines keep the store

Every daemon of the fleet, or only the ones I name?

**Recommendation: every machine my daemon reaches, and every machine that reaches it.**
The point is that a review survives the loss of a machine and can be read where the agents run.
A machine I do not trust with my reviews is not a machine I added.
A review holds parts of the code as the text its threads are anchored to, so whoever has the store has those lines.

#### Whether marks are shared too

Marks are kept by the daemon the app talks to.
A second computer where I sit has its own, so a change I read on one is unread on the other.

**Recommendation: yes, with the same store, in [step 20](plan.md#20-reviews-across-the-fleet).**
A mark is a small record, and the later one holds.
Until then they stay in `review.toml` on one machine, which is all milestone 1 needs.

#### Old records

A store that only grows gets large over years.

**Recommendation: drop the records of a change once its branch has had no checkout and no open pull request for `review.keep_marks`, on every machine by the same rule.**
A record of a merged change is history that the forge and git keep better.
If the factory wants reviews for longer, the time is a setting.

### About the fleet

These belong to milestone 3.

#### The mesh without the internet

Machines find each other through the relay that `[daemon] relay_url` names.
If that relay is on the internet, two machines in the same house lose each other when the internet goes.

**Recommendation: run the relay on the home network, and let machines on one network find each other without any relay.**
The relay is my own already, so it can live in the homelab, next to the Forgejo.
iroh can also discover machines on the local network by itself, and `komrade-net` can remember where a machine was last reached.
With the three, the fleet at home needs nothing outside the house, and a laptop on the road still reaches home through the relay when the relay is reachable from outside.
This changes the fleet's design: a setting in `komrade-net`, and where the relay runs.
It wants a decision of its own.

#### Events across machines

The [event bus](architecture/events.md) is inside one daemon.
Should an event of one machine, such as a session that started, reach the daemons of other machines?

**Recommendation: not now, and probably not as events.**
What machines owe each other is state: a report of what is there, the records of the review store.
State can be asked for again after a machine was away, and an event that was missed is gone.
If a use comes up that needs it, a daemon can put what another machine reports on its own bus, and no feature would know the difference.

#### The machine protocol

Daemons speak `komrade-protocol` on the mesh: a few messages, written with postcard.
A machine's report, the records of the review store, starting a session and attaching a terminal need requests, streams and raw bytes.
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

#### How a forge is set up

`github.com` is known to be GitHub.
Any other host has to be named once, with its kind and its token: `[review.forges."forgejo.home.lan"]`.

**Recommendation: one entry per host in the configuration, and nothing per repository.**
A host cannot be told to be a Forgejo from its name, and asking it costs a request to a server that may not want one.
The token is named by a file or a variable, and is never in `config.toml` itself.
The decision is due with [step 23](plan.md#23-forgejo).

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
| GitHub is reached through `komrade-github` alone. | Tom: "github goes via komrade_github crate, not gh". | [Every forge sits behind its own adapter](townplan/README.md#every-forge-sits-behind-its-own-adapter) |
| komrade is the source of truth for reviews. Every review lives in komrade, on a change with or without a pull request, and none is posted to a forge. Agents now, and the factory later, act on komrade's reviews. | Tom: "I am doing reviews in our own komrade review thing and the agentic software factory will work based on my reviews in komrade, not the ones in GitHub." | [Reviews](domains/reviewing.md#reviews) |
| A forge is an optional source. Without it, or with it down, everything works from git and komrade's own data, and what it last said is kept and shown as old. | Tom: "We should not depend on GitHub. GitHub can go down, so I want things to work offline on my own network/fleet." | [Change](domains/changes.md#change), [without the internet](architecture/README.md#without-the-internet) |
| Looking comes first: the inbox, the diff, the overview, the stacks and what is new since my last look are milestone 1. Review feedback is milestone 2. | Tom: "Review feedback is not high priority yet. I want the inbox + code diff/overview/changes/stacks first, so basically to see what the sessions have changed." | [Milestones](plan.md#milestones) |
| Features are decoupled and react to each other through events. Each feature states its events, and the composition root wires the bus. | Tom: "event driven architecture: I want things to be decoupled and able to react to each other. The composition root wires up the event bus." | [Events](architecture/events.md) |
| Events carry what makes sense for each, and the bus is in memory for now, behind a seam that a Redis or a Kafka can fill later. | Tom: "Just start simple for now, let the events carry what makes sense. It does not need to be perfect yet." | [The bus](architecture/events.md#the-bus) |

### By these specs

Each of these is a call that was left to the design.
The spec gives the reason.

| Decision | Spec |
|---|---|
| A worktree and a pull request are joined by repository and branch, never by a path. | [Repository](domains/fleet.md#repository) |
| An entry of the inbox is a change: a branch of a repository, known from git, from a forge, or from both. | [Change](domains/changes.md#change) |
| A change with a checkout shows what the checkout holds, also when its pull request is behind it. | [Where a diff comes from](domains/changes.md#where-a-diff-comes-from) |
| A change counts unpushed commits, uncommitted changes and new files that git does not ignore. Its base is the branch its session was started from, or else the default branch, and the diff is taken from the merge base. | [What git knows](domains/changes.md#what-git-knows) |
| A stack is built from the bases that git found as well as from pull requests, so it exists without a forge. | [Stack](domains/changes.md#stack) |
| The inbox groups by repository, under the name of the project. | [Groups](domains/changes.md#groups) |
| Marks are review's own. The seen mark keeps the diff I saw, so "new since my last look" needs no forge and no old commits. | [Marks](domains/reviewing.md#marks) |
| Uncommitted changes do not make a change unread; new commits do. | [Read mark](domains/reviewing.md#read-mark) |
| A thread is placed on a new diff by the text of its lines, and is outdated when they are gone. | [Where a thread sits](domains/reviewing.md#where-a-thread-sits) |
| The review store is a set of records that are only added, so two machines that wrote while apart keep everything. | [The review store](domains/reviewing.md#the-review-store) |
| Merging is the one thing review asks a forge to do, as a contract an adapter may leave out. | [Forges](domains/changes.md#forges) |
| The checkouts reach review as an event of the fleet, and no longer as a contract that the daemon fills. | [What it replaces](architecture/events.md#what-it-replaces) |
| A change of the live stream is one repository's whole part of the inbox. | [The live state of review](architecture/control-plane.md#the-live-state-of-review) |
| The control plane stays on one machine, and daemons use the mesh. | [The control plane stays on one machine](townplan/README.md#the-control-plane-stays-on-one-machine) |
| Wire types are the `api` crate's own. | [Principles](architecture/crates.md#principles) |
| What the app decides is a sans-IO crate, `komrade_hq_state`. | [The app is state and a shell](architecture/crates.md#the-app-is-state-and-a-shell) |
| The daemon reads the repository of a clone itself for the checkouts, so the overview and the workspace are not changed. | [The daemon hosts](architecture/README.md#the-daemon-hosts) |
| The diff of a checkout on another machine is read by that machine's daemon and travels over the mesh, in a later step. | [The fleet](architecture/README.md#the-fleet) |
| `docs/architecture.md` is folded into these specs and deleted. | [What became of it](architecture/README.md#what-became-of-docsarchitecturemd) |
| The mockups stay at `docs/specs/pr-review-v1.html` and `docs/specs/pr-review-v2.html`, where the epic links to them. | [Related material](README.md#related-material) |
