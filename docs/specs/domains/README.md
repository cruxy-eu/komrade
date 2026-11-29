# Domains and concepts

Each document in this directory describes one district from the [town plan](../townplan/README.md) and the concepts it owns.

| Document | Concepts |
|---|---|
| [Changes, stacks and the inbox](changes.md) | Change, State, Pull request, Summary, Stack, Position, Checkout, Inbox, Reason, Group, Watching, Old, Forge adapter, Feed, Delivery |
| [Reviewing](reviewing.md) | Mark, Read mark, Seen mark, Viewed mark, Content, Diff, File, Hunk, Line, New, Review, Draft review, Verdict, Thread, Anchor, Suggestion, Outdated, Review log, Kept diff, Review store, Workspace, Store, Workspace context |
| [Fleet](fleet.md) | Machine, Mesh, Home, Forge, Repository, Worktree, Session, Project, Overview, Fleet view, and later Resource, Spec, Status, Declared state, Placement |
| [HQ](hq.md) | Selection, Panel, Focus mode, Command palette, Command, Keymap, Undo history, Setting, Recently opened, Connection |
| [Factories](factory.md), later | Factory, Issue, Workflow, Orchestrator, Agent, and the chain from an issue to a review. At the level of the town plan only. |

The first two documents are one district, Review.
Each document ends with the aggregates of its district: the root, its identifier, its entities and value objects, its invariants and the store that keeps it.
[Identity](../architecture/identity.md) lists what identifies every entity.
Feature, Operation, Answer, Live stream, Snapshot, Change of a stream, Resync, Revision, Run and Follower belong to the [control plane](../architecture/control-plane.md).
Event and Event bus belong to [events](../architecture/events.md).
The composition root and the mount belong to the [architecture](../architecture/README.md#the-daemon-hosts).

## Glossary

| Term | Meaning |
|---|---|
| **Agent** | A worker of the factory, later, at work in a session. |
| **Aggregate** | A set of things that change together and are kept together, behind one root. Everything outside names the root, and a store loads and saves whole roots. |
| **Anchor** | What a thread keeps of the place it was written on: the commit, the file, the lines and their text. Review places the thread on a new diff from it. |
| **Answer** | What an operation returns when it worked. Each operation has its own. |
| **Below** | A change that one of mine is stacked on. It is in the inbox so the stack is whole, and it is never unread. |
| **Change** | The work on one branch of one repository. Known from git through a checkout, from a forge as a pull request, or from both. It is what a row of the inbox is. |
| **Change message** | A message of a live stream that says what one thing is now. The control plane calls it a change too; these documents say "message" where the two could be mixed up. |
| **Checkout** | A branch of a repository that a worktree in my fleet has checked out, with its machine, its worktree and its session. |
| **Command** | A named action of the app. A key, a click and an entry of the palette run the same one. |
| **Command palette** | The search field over actions, pull requests and places to go, opened with `⌘K`. |
| **Content** | Everything about one change that the inbox leaves out: commits and files from git, description, checks and timeline from its forge. Fetched when the change is opened. |
| **Daemon** | The komrade process of one machine. It manages the fleet of sessions and hosts the control plane. |
| **Declared state** | Every resource of the fleet, with what I want of it and what is. Later. Declared once for the whole fleet, and kept by every daemon. |
| **Delivery** | What a feed hands review: the summary of every open pull request of one repository. |
| **Diff** | The files of a pull request as hunks of lines. |
| **Draft review** | A review I have not finished. |
| **Event** | A fact that a feature states: something that happened in it. The composition root routes it to the features that react. |
| **Event bus** | What carries events inside one daemon, from the features to the routing of the composition root. In memory. |
| **Factory** | A part of komrade, later, that turns work orders into changes by itself, with its own issues, workflows, orchestrator and agents. There can be several. Each is declared for the fleet and names the machine it runs on. Reviews are their quality control and are not their own. |
| **Feature** | A named part that a daemon mounts on its control plane, with its own operations and its own live state: `review`, later `sessions`. |
| **Feed** | The contract through which pull requests reach review. The adapter of each forge fills it, by polling or by webhooks as it chooses. |
| **Fleet** | Every machine I run sessions on, with its sessions and worktrees. |
| **Fleet view** | What a daemon knows about its whole fleet at one moment. |
| **Focus mode** | The window with nothing but the strip and the code. |
| **Follower** | A client that has the live stream of a feature open. A feed works while its feature has one. |
| **Forge** | A place where repositories and their pull requests live: GitHub, a Forgejo. Named by its host. For review an optional source, never something it depends on. |
| **Forge adapter** | The crate that speaks to one kind of forge for review: its feed and its content. |
| **Group** | The part of the inbox that belongs to one repository, shown under the name of its project. |
| **Home** | The daemon of the machine the desktop app runs on. The app talks to it alone. |
| **HQ** | The desktop app, `komrade_hq`: where I oversee the fleet, its sessions and their pull requests. |
| **Inbox** | The changes that concern me: the ones of my checkouts, everything stacked on them, and what is below them. |
| **Issue** | A work order of one factory, later. One issue can produce several changes, and a change belongs to one issue, and so to one factory, at most. |
| **Kept diff** | A diff that a mark, a review or the content of a pull request names, kept under the hash of what it holds. |
| **Live stream** | The connection over which a feature sends its state: a snapshot first, and changes after it. |
| **Machine** | A computer that runs a komrade daemon. |
| **Mark** | What review remembers about me and one change: read, seen, viewed. |
| **Mesh** | The machines that reach each other, over iroh. |
| **Mine** | A change whose branch one of my checkouts has. |
| **Mount** | Putting a feature on the control plane of a daemon. |
| **New** | A line or a file that was not part of the change at my seen mark. |
| **Old** | What a forge said before it stopped answering. It is kept and shown, with since when. |
| **Operation** | One request to a feature, with one answer or one error. |
| **Orchestrator** | What moves an issue through its workflow in the factory, later: it starts agents in sessions and hears verdicts. |
| **Outdated** | A thread whose lines are changed or gone in the diff as it is now. |
| **Overview** | Everything on one machine in one read, which its daemon serves to the session picker. It stays as it is. |
| **Panel** | A part of the window that a key shows or hides: the inbox, the file tree, the overview. |
| **Placement** | Where a session runs: a machine I name, or anywhere. A factory names its machine, and its sessions are placed there. |
| **Position** | Where a change sits in its stack: `2/4`. |
| **Project** | A named set of directories on one machine. Local to that machine. |
| **Pull request** | What a forge knows about a change: its number, its title, its state, its checks, its description. |
| **Read mark** | The head commit a change had when I last read it. |
| **Reason** | Why a change is in the inbox: mine, stacked or below. |
| **Recently opened** | The changes I opened last, listed once more on top of the inbox. |
| **Reconciling** | What a daemon does all the time: compare what is declared for its machine with what is there, and act to close the gap. |
| **Repository** | A project's code on a forge, the same from every machine: `github.com/cruxy-eu/komrade`. Its host says which forge it is on. |
| **Resource** | Something I declare for the fleet: a machine, a session, a factory. It has a spec and a status. |
| **Resync** | A message of a live stream that brings the whole state again, to a client that fell behind. |
| **Review** | What I say about a change at one state: comments, a text and a verdict. komrade keeps it, and it is never posted to a forge. The district that holds all of this has the same name. |
| **Review log** | Everything I wrote about one change: its reviews, its threads and their comments. The aggregate that the review store keeps. |
| **Review store** | The store of the workspace that keeps the review log of each change. |
| **Revision** | A number that rises with every change of a feature's state. The later one is the newer state. |
| **Run** | One life of a daemon, from start to stop, with a random ID. A revision means something in the run that gave it. |
| **Seen mark** | The state of a change's diff when I last looked it through, kept with that diff. |
| **Selection** | The change the window is about, and the file and line I am at. |
| **Session** | A tmux session that works in a worktree. Named by its `SessionId`. Later also a resource I declare, which a daemon makes into a tmux session on the machine it is placed on. |
| **Setting** | A default of the app that a key overrides for the moment. |
| **Snapshot** | The first message of a live stream: the whole state. |
| **Spec** | What I want of a resource. I write it, from any machine. |
| **Stack** | A tree of changes, each stacked on the one whose branch is its base. It exists with or without pull requests. |
| **Stacked** | A change that builds on one of the inbox, and that no checkout of mine has. |
| **State** | What git knows of a checkout at one moment: its base, its head commit, what is unpushed and uncommitted, and a hash of its diff. |
| **Status** | What is, for a resource. Only the machine that runs the thing writes it. |
| **Store** | Something that keeps the roots of one aggregate for a feature, behind a contract of that feature: it loads, saves and drops whole roots. |
| **Strip** | The one line above the code with everything about the change that is not code. |
| **Suggestion** | The lines a comment would put in place of the ones it is on. |
| **Summary** | What review holds of every open pull request of a watched repository. |
| **Suspended** | A session whose worktree is there and whose tmux session is not, because I said so. |
| **Thread** | A conversation on a line, a range of lines or the change as a whole. Open, resolved or outdated. komrade's own. |
| **Undo history** | The steps I can take back in the app: each an operation and its inverse. In memory, per window, lost on quit. |
| **Unread** | A change without a read mark, or whose head commit is another one than its read mark names. |
| **Verdict** | What a review decides: comment, approve or request changes. |
| **Verdict event** | What review states when I finish a review: `ChangeApproved`, `ChangesRequested` or `ChangeCommented`, about one change at one state. |
| **Viewed mark** | A file I marked as viewed, kept with a hash of its patch. |
| **Watching** | Review asks the feed of a forge for a repository because one of my checkouts names it. |
| **Workflow** | The phases an issue goes through in the factory, later. With the orchestrator, a production line. |
| **Workspace** | Where komrade keeps what it must not lose: the stores of every feature. On one machine, in SQLite for now. |
| **Workspace context** | The one trait that defines the stores of every feature. The composition root writes it and picks what is behind each store. |
| **Worktree** | A directory on one machine with one branch of a repository checked out. Named by its machine and its path. |
