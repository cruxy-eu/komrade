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

**Recommendation: read only, up to [step 13](plan.md#13-since-my-last-review).**
Most pull requests here are opened by agents under my own login, and GitHub refuses a verdict on those.
What I do with them is read what changed and tell the session what to fix.
Unread, content and "new since my last review" serve that in full, and each later step adds to a version that is already in use.
Verdicts, comments and merging follow in [step 14](plan.md#14-review-actions), and inline threads in [step 15](plan.md#15-inline-threads).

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
When GitHub no longer has the commit, the app shows everything as new and says why.

#### Where a draft review lives

In the memory of the app, in a file of review, or as a pending review on GitHub?

**Recommendation: as a pending review on GitHub.**
GitHub has the concept: one pending review per pull request, visible only to me, sent as a whole.
It survives a restart of the app and of the daemon, shows on the pull request page too, and needs no second store that can disagree.
It costs a request per comment.
The decision is due with [step 15](plan.md#15-inline-threads).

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
The decision is due with [step 17](plan.md#17-sessions-in-the-app).

#### The picker's pull requests

The session picker shows the pull request of each worktree and merges it with `m`.
It gets them from the daemon's overview, which asks `gh` itself, per local clone.
Review is a second asker of the same question.

**Recommendation: the overview stops carrying pull requests in [step 16](plan.md#16-the-sessions-feature), and the picker reads them from review.**
One feed then asks GitHub, and the picker gets stacks and checks for free.
Until then both ask.
The menu bar item's switch for polling GitHub governs the overview alone: review asks only while an app is open.
This removes something that was built, so it wants a nod.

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

## Settled

### By the epic

| Decision | Spec |
|---|---|
| Sessions and worktrees come from the daemon. | [Fleet](domains/fleet.md) |
| All pull requests come from review, by polling first and webhooks later, behind one contract. | [The feed](domains/pull-requests.md#the-feed) |
| The daemon hosts the control plane and mounts review. | [The daemon hosts](architecture/README.md#the-daemon-hosts) |
| The sidebar works like the session picker, with every pull request of my sessions and the stacks on them. | [Inbox](domains/pull-requests.md#inbox), [the inbox list](domains/desktop.md#the-inbox-list) |
| Shared `komrade_control_*` crates, and one `api`, `server` and `client` group per feature. | [Crate layout](architecture/crates.md) |
| Mockup version 2 with the command palette, and a native gpui diff. | [Desktop app](domains/desktop.md) |

### By these specs

Each of these is a call that the epic left to the design.
The spec gives the reason.

| Decision | Spec |
|---|---|
| Review computes the inbox, not the app. It gets my branches through a contract of its own, the checkouts. | [Review is downstream of the fleet](townplan/README.md#review-is-downstream-of-the-fleet) |
| A worktree and a pull request are joined by repository and branch, never by a path. | [Repository](domains/fleet.md#repository) |
| Review runs once, in the daemon the app talks to. Every daemon mounts it, and it rests where nobody follows. | [The fleet](architecture/README.md#the-fleet) |
| The inbox groups by repository, under the name of the project. | [Groups](domains/pull-requests.md#groups) |
| Marks are review's own, in one file, and the reviewed mark is not GitHub's. | [Marks](domains/reviewing.md#marks) |
| A change of the live stream is one repository's whole part of the inbox. | [The live state of review](architecture/control-plane.md#the-live-state-of-review) |
| The control plane is served on the daemon's Unix socket alone. | [Over the network](architecture/control-plane.md#over-the-network) |
| The control plane stays on one machine, and daemons use the mesh. | [The control plane stays on one machine](townplan/README.md#the-control-plane-stays-on-one-machine) |
| Wire types are the `api` crate's own. | [Principles](architecture/crates.md#principles) |
| What the app decides is a sans-IO crate, `komrade_desktop_state`. | [The app is state and a shell](architecture/crates.md#the-app-is-state-and-a-shell) |
| The mockups stay at `docs/specs/pr-review-v1.html` and `docs/specs/pr-review-v2.html`, where the epic links to them. | [Related material](README.md#related-material) |
