# Open questions

The first part lists the decisions that are still open, each with a recommendation.
The second part lists the decisions that were settled, and the spec that now holds them.

Where a spec had to pick an answer to be written at all, it follows the recommendation and says so.

## Still open

### From the epic

#### The pull requests below mine

Does a stack also list the pull requests below a session's own, down to the default branch, when I have no session for them?

**Recommendation: yes, the ones on the path down to the root, and no others.**
The strip says `2/4`, and that only means something when the stack is whole.
What a pull request builds on is what I need to judge it.
They cost nothing: review holds their summaries already.
They are listed with the reason [below](domains/pull-requests.md#inbox), drawn dimmer, and never unread, so they add no work.
The other children of a pull request below mine are not listed: they are someone else's branch of the tree.

#### Which repositories review watches

The ones of my sessions, or the configured projects?

**Recommendation: the repositories of my [checkouts](domains/pull-requests.md#checkout).**
A checkout is a session or a worktree, on any machine of the fleet.
A project is a set of directories on one machine: it can hold many clones I never work in, and a devbox need not have the same projects.
A checkout says that I work there, and review needs the checkouts anyway to know which pull requests are mine.

One cost stays.
A clone with nothing but its `main` worktree is a checkout too, so its repository is watched, and asked every minute for pull requests that are never mine.
With many clones that is many questions.
When it shows, review tells the feed which watched repositories have no entry in the inbox, and the feed asks those less often.

#### How webhooks reach the daemon

`gh webhook forward`, a relay, or a GitHub App?

**Recommendation: decide when polling proves too slow, and then a GitHub App with a small relay.**
Polling once a minute is enough to judge the app, and the feed is a contract so that this can wait.
`gh webhook forward` needs admin rights on each repository and allows one listener per repository, so it does not fit an organisation I do not administer.
A GitHub App is installed once per organisation.
Its webhooks need an address on the internet, and a daemon on a laptop has none: a small relay next to the iroh relay takes them, and the home daemon connects out to it.

#### What the first version can do

Read only, approve and request changes and comment, or the full review with inline threads?

**Recommendation: read only, up to [step 14](plan.md#14-since-my-last-review).**
Most pull requests here are opened by agents under my own login, and GitHub refuses a verdict on those.
What I do with them is read what changed and tell the session what to fix, often before a pull request exists.
Unread, content and "new since my last review" serve that in full, and each later step adds to a version that is already in use.
Verdicts, comments and merging follow in [step 15](plan.md#15-review-actions), and inline threads in [step 16](plan.md#16-inline-threads).

#### Where read and unread come from

Kept by review, or taken from GitHub's notifications?

**Recommendation: kept by review.**
GitHub notifies me of nothing I did myself, and an agent that pushes under my login is me.
A notification is about a conversation, and unread here is about a commit.
Review keeps the reviewed commit of each pull request anyway, and the read mark is one more field next to it.

### From these specs

#### What makes a pull request unread

New commits do, in the first version.
Should a comment or a review by someone else do so too, or a check that turns red?

**Recommendation: commits alone until threads exist, then comments of others as well.**
A summary does not say who touched a pull request last, so `updated_at` alone would mark my own actions as news.
With [threads](domains/reviewing.md#threads), review knows the author of each comment.
A failing check shows on the row already, and should not make a pull request unread.

#### Keeping the reviewed diff

"New since my last review" needs the diff of the pull request at the commit I reviewed.
After a force-push, GitHub keeps that commit for a while, and promises nothing.

**Recommendation: ask GitHub by commit first, and keep the diff on disk only if commits turn out to be gone in practice.**
Keeping it is a file per reviewed pull request and a second thing that survives a restart.
Review keeps such a file for a local change already, because no commit names what was reviewed there, so the way to do it exists.
When GitHub no longer has the commit, the app shows everything as new and says why.

#### Where a draft review lives

In the memory of the app, in a file of review, or as a pending review on GitHub?

**Recommendation: as a pending review on GitHub.**
GitHub has the concept: one pending review per pull request, visible only to me, sent as a whole.
It survives a restart of the app and of the daemon, shows on the pull request page too, and needs no second store that can disagree.
It costs a request per comment.
The decision is due with [step 16](plan.md#16-inline-threads).
The draft of a [local change](domains/pull-requests.md#local-change) has no place on GitHub, so review keeps that one itself whatever is decided here.

#### Viewed files on GitHub

GitHub keeps which files I viewed, per pull request.

**Recommendation: keep viewed marks in review first, and tell GitHub too once writing to GitHub exists.**
Review needs the mark with the patch it belongs to, which GitHub's own state does not give.
Telling GitHub as well makes the pull request page agree with the app.

#### Pull requests from forks

A pull request from my fork lives in another repository than the one my worktree names, so review does not find it by [repository and branch](domains/pull-requests.md#checkout).

**Recommendation: leave it out until it is needed.**
The repositories here are worked on with branches, not forks.
When it is needed, a checkout also names the repository its clone was forked from, and review watches that one for a head of `owner:branch`.

#### Opening a session from the app

`T` opens the session of a pull request.
What does that do: bring the terminal with its tmux session to the front, open a new terminal window, or show a terminal inside the app?

**Recommendation: ask the fleet to switch my tmux client to the session, as the picker does, and no terminal in the app.**
The session is a tmux session, and tmux is where I work with it.
A session on another machine opens as `komrade attach` will open it.
The decision is due with [step 18](plan.md#18-sessions-in-the-app).

#### Marks on two computers

Marks are kept by the home daemon.
A second computer where I sit has its own, so a pull request I read on one is unread on the other.

**Recommendation: accept it for now.**
One computer is where the app runs today.
When it hurts, my own daemons can exchange marks over the mesh, which is the fleet's work.

#### Syntax highlighting

Which highlighter colours the code, and where does it run?

**Recommendation: the highlighter of `gpui-component`, in `komrade_desktop`.**
Colouring is drawing, not a decision, so it needs no place in the state.
It is looked at again if a large split diff becomes slow.

#### Rebinding keys

Can I change which key runs a command?

**Recommendation: not in the first versions.**
The keymap is data of `komrade_desktop_state`, so a file can replace it later without a change to a command.

### About local changes

#### A checkout that is ahead of its pull request

Once a branch has a pull request, the pull request is what the inbox lists, with the diff that GitHub has.
The checkout may hold more: commits that are not pushed, and uncommitted changes.

**Recommendation: review the pull request, and add the checkout's own diff later if it is missed.**
The requirement is the diff of a checkout that has no pull request yet.
The same contract can summarize every checkout, so the strip can later say that a checkout is ahead of its pull request, and a switch can show its diff instead.

#### Clones without a remote on GitHub

A worktree of a clone that has no remote on GitHub has no [repository](domains/fleet.md#repository), so it is no checkout and has no local change.

**Recommendation: leave them out.**
The requirement is about work that will become a pull request.
Listing them needs a second kind of group, named after the clone and not after a repository, for a case that has not come up.

### About the existing crates

#### `komrade-issue` and `komrade-workflow`

Are the issue and the workflow domains part of the factory's future, or do they go?

**Recommendation: keep them with the factory.**
`komrade-factory`, `komrade-orchestrator` and `komrade-store-sqlite` all depend on them, so they cannot go while those stay.
They are small domain crates that cost nothing to keep, and the factory is not designed yet, so it is too early to say that it will not want them.
Decide with the first design of the factory.

#### Today's API

The epic says that today's `komrade-api-*` move onto the control plane as `komrade_sessions_*`.
The session picker reads that API, and the picker is not to be changed.

**Recommendation: leave `komrade-api-*` where it is, and let the sessions feature stand next to it.**
The app gets what it needs from the feature, and the picker, the CLI and the menu bar item keep what works.
Moving a client is a decision of its own, to take when one of them needs something that only a live stream gives.

#### The machine protocol

Daemons speak `komrade-protocol` on the mesh: a few messages, written with postcard.
A machine's report, starting a session and attaching a terminal need requests, streams and raw bytes.
The former architecture document planned irpc for that, with a `-spec`, a `-server` and a `-client` crate.

**Recommendation: decide with the first streamed call, the report of a machine, and keep `komrade-protocol` as the one crate that knows the messages.**
The split between what is said (`komrade-protocol`) and how it travels (`komrade-net`) exists and works.
Whether irpc frames the messages is a detail inside it, and review does not depend on the answer.

## Settled

### By the epic

| Decision | Spec |
|---|---|
| Sessions and worktrees come from the daemon. | [Fleet](domains/fleet.md) |
| All pull requests of the app come from review, by polling first and webhooks later, behind one contract. | [The feed](domains/pull-requests.md#the-feed) |
| The daemon hosts the control plane and mounts review. | [The daemon hosts](architecture/README.md#the-daemon-hosts) |
| The sidebar works like the session picker, with every pull request of my sessions and the stacks on them. | [Inbox](domains/pull-requests.md#inbox), [the inbox list](domains/desktop.md#the-inbox-list) |
| Shared `komrade_control_*` crates, and one `api`, `server` and `client` group per feature. | [Crate layout](architecture/crates.md) |
| Mockup version 2 with the command palette, and a native gpui diff. | [Desktop app](domains/desktop.md) |

### By Tom

These were put to Tom while the specs were written.

| Decision | Reason | Spec |
|---|---|---|
| Review computes the inbox, not the app. It gets my branches through a contract of its own, the checkouts, which the daemon fills. | The join is logic, so it belongs in a sans-IO crate, and one stream then brings rows that are complete. | [Review is downstream of the fleet](townplan/README.md#review-is-downstream-of-the-fleet) |
| Every daemon mounts review, and review asks GitHub only while someone follows its stream. | A pull request is a fact about GitHub, so one daemon asks: the one the app talks to. A daemon nobody follows costs nothing. | [The fleet](architecture/README.md#the-fleet) |
| The control plane is served on the daemon's Unix socket alone. | Review acts on GitHub as me, and the TCP listener has no authentication. | [Over the network](architecture/control-plane.md#over-the-network) |
| The session picker is not changed. Pull requests stay in the session overview as they are, and the picker, the menu bar item's switch for polling GitHub and the cache of `komrade-github` keep working unchanged. | Tom: "do not change the session picker!!" The specs had proposed to take pull requests out of the overview and let the picker read them from review, so that one thing asks GitHub. Two lookups side by side are accepted instead. | [Worktrees, projects and the overview](architecture/fleet.md#worktrees-projects-and-the-overview) |
| The agent software factory waits. Its crates stay in the repository, and nothing in this design builds on them. | Tom: "any agent software factory crate is not relevant yet, but everything around sessions in tmux is." | [The agent software factory](README.md#future-the-agent-software-factory) |
| `komrade-console` and `komrade-tmux-layout` are dropped. | The desktop app is the UI, and nothing applies a layout. | [Dropped](architecture/crates.md#dropped) |
| `komrade-agent` waits with the factory, and no step removes it. | It was on the list to drop, but `komrade-orchestrator` uses it for the agent that a phase starts, so it cannot go while the orchestrator stays. | [The agent software factory](README.md#future-the-agent-software-factory) |
| A checkout without a pull request is listed in the inbox, and its diff is read from the checkout through git. | Tom: "if there is no PR yet, I should be able to view the diff from a local checkout." | [Local change](domains/pull-requests.md#local-change) |

### By these specs

Each of these is a call that the epic left to the design.
The spec gives the reason.

| Decision | Spec |
|---|---|
| A worktree and a pull request are joined by repository and branch, never by a path. | [Repository](domains/fleet.md#repository) |
| The inbox groups by repository, under the name of the project. | [Groups](domains/pull-requests.md#groups) |
| Marks are review's own, in one file, and the reviewed mark is not GitHub's. | [Marks](domains/reviewing.md#marks) |
| A change of the live stream is one repository's whole part of the inbox. | [The live state of review](architecture/control-plane.md#the-live-state-of-review) |
| The control plane stays on one machine, and daemons use the mesh. | [The control plane stays on one machine](townplan/README.md#the-control-plane-stays-on-one-machine) |
| Wire types are the `api` crate's own. | [Principles](architecture/crates.md#principles) |
| What the app decides is a sans-IO crate, `komrade_desktop_state`. | [The app is state and a shell](architecture/crates.md#the-app-is-state-and-a-shell) |
| The daemon reads the repository of a clone itself for review's checkouts, so the overview and the workspace are not changed. | [The daemon hosts](architecture/README.md#the-daemon-hosts) |
| `docs/architecture.md` is folded into these specs and deleted. | [What became of it](architecture/README.md#what-became-of-docsarchitecturemd) |
| A local change counts unpushed commits, uncommitted changes and new files that git does not ignore. Its base is the branch its session was started from, or else the default branch, and the diff is taken from the merge base. | [Local change](domains/pull-requests.md#local-change) |
| Uncommitted changes do not make a local change unread; new commits do. | [Marks of a local change](domains/reviewing.md#marks-of-a-local-change) |
| The diff of a checkout on another machine is read by that machine's daemon and travels over the mesh, in a later step. | [The fleet](architecture/README.md#the-fleet) |
| The mockups stay at `docs/specs/pr-review-v1.html` and `docs/specs/pr-review-v2.html`, where the epic links to them. | [Related material](README.md#related-material) |
