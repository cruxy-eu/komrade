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

GitHub's adapter polls first.
When it listens instead: `gh webhook forward`, a relay, or a GitHub App?

**Recommendation: decide when polling proves too slow, and then a GitHub App with a small relay.**
Polling once a minute is enough to judge the app, and how a feed knows is inside its adapter so that this can wait.
`gh webhook forward` needs admin rights on each repository and allows one listener per repository, so it does not fit an organisation I do not administer.
A GitHub App is installed once per organisation.
Its webhooks need an address on the internet, and a daemon on a laptop has none: a small relay next to the iroh relay takes them, and the home daemon connects out to it.
A Forgejo in the homelab reaches a daemon on the same network directly, so its adapter can listen from the start.

#### What the first version can do

Read only, approve and request changes and comment, or the full review with inline threads?

**Recommendation: read everything, review in full locally, and write to a forge later.**
Most pull requests here are opened by agents under my own login, and GitHub takes no verdict on those.
What I do is read what changed and tell the session what to fix, often before a pull request exists.
[Local reviews](domains/reviewing.md#local-reviews) serve that in full, in [step 11](plan.md#11-local-reviews), with no forge involved, and unread, content and "new since my last review" follow up to [step 15](plan.md#15-since-my-last-review).
Sending a review of a pull request to its forge, and merging, follow in [step 16](plan.md#16-reviews-of-pull-requests-go-to-their-forge), and the forge's threads in [step 17](plan.md#17-threads-of-the-forge).

#### Where read and unread come from

Kept by review, or taken from the notifications of a forge?

**Recommendation: kept by review.**
GitHub notifies me of nothing I did myself, and an agent that pushes under my login is me.
A notification is about a conversation, and unread here is about a commit.
Review keeps the reviewed commit of each pull request anyway, and the read mark is one more field next to it.
A local change has no forge to notify me, and each forge notifies in its own way.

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
After a force-push, a forge keeps that commit for a while, and promises nothing.

**Recommendation: ask the forge by commit first, and keep the diff on disk only if commits turn out to be gone in practice.**
Keeping it is a file per reviewed pull request more.
Review keeps the diff with every local review already, because no commit names what was reviewed there, so the way to do it exists.
When the forge no longer has the commit, the app shows everything as new and says why.

#### Viewed files on the forge

GitHub keeps which files I viewed, per pull request, and other forges may too.

**Recommendation: keep viewed marks in review, and tell a forge too once its adapter can.**
Review needs the mark with the patch it belongs to, which a forge's own state does not give, and a local change has no forge.
Telling the forge as well makes the pull request page agree with the app.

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
The decision is due with [step 18](plan.md#19-sessions-in-the-app).

#### Marks on two computers

Marks and local reviews are kept by the home daemon.
A second computer where I sit has its own, so a pull request I read on one is unread on the other, and a local review I wrote on one is not on the other.

**Recommendation: accept it for now.**
One computer is where the app runs today.
When it hurts, my own daemons can exchange marks over the mesh, which is the fleet's work.

#### Syntax highlighting

Which highlighter colours the code, and where does it run?

**Recommendation: the highlighter of `gpui-component`, in `komrade_hq`.**
Colouring is drawing, not a decision, so it needs no place in the state.
It is looked at again if a large split diff becomes slow.

#### Rebinding keys

Can I change which key runs a command?

**Recommendation: not in the first versions.**
The keymap is data of `komrade_hq_state`, so a file can replace it later without a change to a command.

### About local changes

#### A checkout that is ahead of its pull request

Once a branch has a pull request, the pull request is what the inbox lists, with the diff that its forge has.
The checkout may hold more: commits that are not pushed, and uncommitted changes.

**Recommendation: review the pull request, and add the checkout's own diff later if it is missed.**
The requirement is the diff of a checkout that has no pull request yet.
The same contract can summarize every checkout, so the strip can later say that a checkout is ahead of its pull request, and a switch can show its diff instead.

#### Local threads after a pull request is opened

The local reviews of a branch stay local when it gets a pull request.
Their open threads could then leave the diff and live in the overview alone, or keep showing in the diff next to the forge's threads.

**Recommendation: keep showing the open ones in the diff, marked as local.**
What I asked for yesterday is still unanswered when the agent opens a pull request, and the diff is where I check it.
Two kinds of thread in one diff are told apart by their mark, and a resolved local thread leaves the diff as any other.
The specs are written this way; the other way is a filter.

#### Clones without a remote

A worktree of a clone that has no remote has no [repository](domains/fleet.md#repository), so it is no checkout and has no local change.
A clone whose remote is on a host without a forge has one: its local changes are listed and reviewed, and it has no pull requests.

**Recommendation: leave clones without any remote out.**
Listing them needs a second kind of group, named after the clone and not after a repository, for a case that has not come up.

#### How a forge is set up

`github.com` is known to be GitHub.
Any other host has to be named once, with its kind and its token: `[review.forges."forgejo.home.lan"]`.

**Recommendation: one entry per host in the configuration, and nothing per repository.**
A host cannot be told to be a Forgejo from its name, and asking it costs a request to a server that may not want one.
The token is named by a file or a variable, and is never in `config.toml` itself.
The decision is due with [step 23](plan.md#23-forgejo).

#### How `komrade-github` reaches GitHub

GitHub's adapter goes through `komrade-github`, and no adapter runs `gh`.
`komrade-github` itself runs the `gh` CLI today, for the overview and the picker too.

**Recommendation: leave that inside `komrade-github`, and change it only for a reason of its own.**
Review cannot tell how the crate reaches GitHub.
`gh` brings the login for free, and the overview that the session picker reads goes through the same code, which is not to change.
If the content or the reviews need more than `gh` gives, the crate can speak to GitHub's API next to it.

### About the fleet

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
| All pull requests of the app come from review, by polling first and webhooks later, behind one contract. | [The feed](domains/pull-requests.md#the-feed), now filled by the adapter of each [forge](domains/pull-requests.md#forges) |
| The daemon hosts the control plane and mounts review. | [The daemon hosts](architecture/README.md#the-daemon-hosts) |
| The sidebar works like the session picker, with every pull request of my sessions and the stacks on them. | [Inbox](domains/pull-requests.md#inbox), [the inbox list](domains/hq.md#the-inbox-list) |
| Shared `komrade_control_*` crates, and one `api`, `server` and `client` group per feature. | [Crate layout](architecture/crates.md) |
| Mockup version 2 with the command palette, and a native gpui diff. | [HQ](domains/hq.md) |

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
| `komrade-issue` and `komrade-workflow` wait with the factory too. | `komrade-factory`, `komrade-orchestrator` and `komrade-store-sqlite` depend on them, so they cannot go while those stay. | [The agent software factory](README.md#future-the-agent-software-factory) |
| Today's `komrade-api-*` does not move onto the control plane. The sessions feature stands next to it. | The session picker reads through it, and the picker is not changed. The epic had it move as `komrade_sessions_*`. | [Sessions, later](architecture/control-plane.md#sessions-later) |
| `komrade-agent` waits with the factory, and no step removes it. | It was on the list to drop, but `komrade-orchestrator` uses it for the agent that a phase starts, so it cannot go while the orchestrator stays. | [The agent software factory](README.md#future-the-agent-software-factory) |
| A checkout without a pull request is listed in the inbox, and its diff is read from the checkout through git. | Tom: "if there is no PR yet, I should be able to view the diff from a local checkout." | [Local change](domains/pull-requests.md#local-change) |
| Review is generic over forges. One adapter for each kind of forge fills the feed, the content and the actions, and chooses itself whether it polls or listens. A repository's forge follows from its remote. | Tom will run a Forgejo in his homelab next to GitHub. | [Forges](domains/pull-requests.md#forges) |
| GitHub is reached through `komrade-github` alone. | Tom: "github goes via komrade_github crate, not gh". | [Every forge sits behind its own adapter](townplan/README.md#every-forge-sits-behind-its-own-adapter) |
| A checkout without a pull request is reviewed in full, and that review stays local: it never goes to a forge, also not when a pull request is opened later. | Tom: "the reviews have to stay local, not go to github." | [Local reviews](domains/reviewing.md#local-reviews) |

### By these specs

Each of these is a call that the epic left to the design.
The spec gives the reason.

| Decision | Spec |
|---|---|
| A worktree and a pull request are joined by repository and branch, never by a path. | [Repository](domains/fleet.md#repository) |
| The inbox groups by repository, under the name of the project. | [Groups](domains/pull-requests.md#groups) |
| Marks are review's own, in one file, and the reviewed mark is not a forge's. | [Marks](domains/reviewing.md#marks) |
| A change of the live stream is one repository's whole part of the inbox. | [The live state of review](architecture/control-plane.md#the-live-state-of-review) |
| The control plane stays on one machine, and daemons use the mesh. | [The control plane stays on one machine](townplan/README.md#the-control-plane-stays-on-one-machine) |
| Wire types are the `api` crate's own. | [Principles](architecture/crates.md#principles) |
| What the app decides is a sans-IO crate, `komrade_hq_state`. | [The app is state and a shell](architecture/crates.md#the-app-is-state-and-a-shell) |
| The daemon reads the repository of a clone itself for review's checkouts, so the overview and the workspace are not changed. | [The daemon hosts](architecture/README.md#the-daemon-hosts) |
| `docs/architecture.md` is folded into these specs and deleted. | [What became of it](architecture/README.md#what-became-of-docsarchitecturemd) |
| A local change counts unpushed commits, uncommitted changes and new files that git does not ignore. Its base is the branch its session was started from, or else the default branch, and the diff is taken from the merge base. | [Local change](domains/pull-requests.md#local-change) |
| Uncommitted changes do not make a local change unread; new commits do. | [Marks of a local change](domains/reviewing.md#marks-of-a-local-change) |
| The diff of a checkout on another machine is read by that machine's daemon and travels over the mesh, in a later step. | [The fleet](architecture/README.md#the-fleet) |
| A draft is kept by review until I finish it, for a pull request and a local change alike, and not as a pending review on a forge. Local reviews need the store anyway, it is the same for every forge, and it works without a network. | [Draft review](domains/reviewing.md#draft-review) |
| Local reviews are kept in `reviews/`, one file per branch, by repository and branch, and not in `review.toml`. A crate of its own, `komrade_review_files`, writes the files. | [Where reviews are kept](domains/reviewing.md#where-reviews-are-kept) |
| A thread is placed on a new diff by the text of its lines, and is outdated when they are gone. | [Where a thread sits](domains/reviewing.md#where-a-thread-sits) |
| When a pull request is opened, the local reviews stay next to it as local history. | [When a pull request is opened](domains/reviewing.md#when-a-pull-request-is-opened) |
| The mockups stay at `docs/specs/pr-review-v1.html` and `docs/specs/pr-review-v2.html`, where the epic links to them. | [Related material](README.md#related-material) |
