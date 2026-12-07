# Domains and concepts

Each document in this directory describes one district from the [town plan](../townplan/README.md) and the concepts it owns.

| Document | Concepts |
|---|---|
| [Changes, stacks and the inbox](changes.md) | Change, Pull request, Summary, Draft, Stack, Position, Inbox, Reason, Group, Old, Forge adapter, Feed, Delivery, Review's clone |
| [Reviewing](reviewing.md) | Mark, Read mark, Seen mark, Viewed mark, Content, Diff, File, Hunk, Line, New, Review, Draft review, Verdict, Thread, Anchor, Suggestion, Outdated, Review log, Kept diff, Review store, Workspace, Store, Workspace context |
| [Fleet](fleet.md) | Machine, Mesh, Home, Forge, Repository, Worktree, Session, Project, Overview, Fleet view |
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
| **Attachment** | Something a row of the inbox is about: a session, a worktree, a branch, a pull request, the position of its branch in its stack. A row needs none. |
| **Change** | The work on one branch of one repository. Review knows it while a checkout has its branch or a forge has an open pull request of it. A pull request, a diff, a mark and a review hang off it, and a row of the inbox reaches it by the branch that is attached to it. |
| **Change message** | A message of a live stream that says what one thing is now. The control plane calls it a change too; these documents say "message" where the two could be mixed up. |
| **Command** | A named action of the app. A key, a click and an entry of the palette run the same one. |
| **Command palette** | The search field over actions, pull requests and places to go, opened with `⌘K`. |
| **Content** | Everything about one change that the inbox leaves out: commits and files from git, description, checks and timeline from its forge. It is the live state of a change, read while someone has the change open. |
| **Display options** | The menu of the inbox list in the app: "Changed in", which head counts as unread, and whether only items with a pull request are shown. Kept in `hq.toml`. |
| **Daemon** | The komrade process of one machine. It manages the fleet of sessions and hosts the control plane. |
| **Declared state** | Later: what I want of the whole fleet, its machines, sessions and factories, declared once and made true by each daemon for its own machine. Sketched, not designed in full. |
| **Delivery** | What a feed hands review: the summary of every open pull request that concerns me on one forge. |
| **Draft** | A pull request that is not ready yet. An agent opens one when it starts, so its work is in the inbox from its first push. |
| **Diff** | The files of a pull request as hunks of lines. |
| **Draft review** | A review I have not finished. |
| **Event** | A fact that a feature states: something that happened in it. The composition root routes it to the features that react. |
| **Event bus** | What carries events inside one daemon, from the features to the routing of the composition root. In memory. |
| **Factory** | A part of komrade, later, that turns work orders into changes by itself, with its own issues, workflows, orchestrator and agents. There can be several. Each is declared for the fleet and names the machine it runs on. Reviews are their quality control and are not their own. |
| **Feature** | A named part that a daemon mounts on its control plane, with its own operations and its own live state: `review`, later `sessions`. |
| **Feed** | The contract through which pull requests reach review, as a stream. The adapter of each forge fills it: GitHub's by asking when someone looks, with no timer, Forgejo's from webhooks. |
| **Fleet** | Every machine I run sessions on, with its sessions and worktrees. |
| **Fleet view** | What a daemon knows about its whole fleet at one moment. |
| **Focus mode** | The window with nothing but the strip and the code. |
| **Follower** | A client that has a live stream open: the one of a feature, or the one of a subject. Review works on the inbox while the inbox has one, and on a change while that change has one. |
| **Forge** | A place where repositories and their pull requests live: GitHub, a Forgejo. Named by its host. Review is built from what forges know, and keeps working from what they last said when one cannot be reached. |
| **Forge adapter** | The crate that speaks to one kind of forge for review: its feed and its content. |
| **Group** | The part of the inbox that belongs to one repository, shown under the name of its project. |
| **Head** | The commit a change is at. A change has a local head, the commit a checkout on this machine has its branch at, a pushed head, the head of its pull request, or both. |
| **Home** | The daemon of the machine the desktop app runs on. The app talks to it alone. |
| **HQ** | The desktop app, `komrade_hq`: where I oversee the fleet, its sessions and their pull requests. |
| **Inbox** | What a screen is built from: groups of items, and the sources they were learned from. It maps the changes that review knows and my checkouts to items. |
| **Item** | A row of a group of the inbox, with everything under it. It has one read state and one moment of its last activity. |
| **Issue** | A work order of one factory, later. One issue can produce several changes, and a change belongs to one issue, and so to one factory, at most. |
| **Kept diff** | A diff that a mark or a review names, kept under the hash of what it holds. |
| **Last activity** | The one moment an item last moved, `changed_at`: the newest of a commit here, what its forge says of its pull request, what happened in its session, and later my reviews. My reading is none. |
| **Live stream** | The connection over which a feature sends a state: a snapshot first, and changes after it. A feature has one for its own state, and one for each subject that someone follows. |
| **Machine** | A computer that runs a komrade daemon. |
| **Mark** | What review remembers about me and one change: read, seen, viewed. |
| **Mesh** | The machines that reach each other, over iroh. |
| **Mine** | A change whose pull request I opened. |
| **Mount** | Putting a feature on the control plane of a daemon. |
| **New** | A line or a file that was not part of the change at my seen mark. |
| **Old** | What a forge said before it stopped answering. It is kept and shown, with since when. |
| **Operation** | One request to a feature, with one answer or one error. |
| **Orchestrator** | What moves an issue through its workflow in the factory, later: it starts agents in sessions and hears verdicts. |
| **Outdated** | A thread whose lines are changed or gone in the diff as it is now. |
| **Overview** | Everything on one machine in one read, which its daemon serves to the session picker. It stays as it is. |
| **Panel** | A part of the window that a key shows or hides: the inbox, the file tree, the overview. |
| **Position** | Where a change sits in its stack: `2/4`. |
| **Project** | A named set of directories on one machine. Local to that machine. |
| **Pull request** | What a forge knows about a change: its number, its title, its state, its checks, its description. |
| **Read state** | How I stand with what is behind a row of the inbox: `read` or `unread`, with how many things are new when that is known. A field of the row, and no attachment. |
| **Read mark** | The commit I read a change up to: the head I had on the screen. It is on the change. |
| **Recently opened** | The changes I opened last, listed once more on top of the inbox. |
| **Repository** | A project's code on a forge, the same from every machine: `github.com/cruxy-eu/komrade`. Its host says which forge it is on. |
| **Resync** | A message of a live stream that brings the whole state again, to a client that fell behind. |
| **Review** | What I say about a change at one state: comments, a text and a verdict. komrade keeps it, and it is never posted to a forge. The district that holds all of this has the same name. |
| **Review log** | Everything I wrote about one change: its reviews, its threads and their comments. The aggregate that the review store keeps. |
| **Review store** | The store of the workspace that keeps the review log of each change. |
| **Review's clone** | A bare clone of a repository that review keeps itself, in komrade's data directory. The head of a pull request is fetched into it once, and every diff is read there. |
| **Revision** | A number that rises with every change of a feature's state. The later one is the newer state. |
| **Run** | One life of a daemon, from start to stop, with a random ID. A revision means something in the run that gave it. |
| **Seen mark** | The state of a change's diff when I last looked it through, kept with that diff. |
| **Selection** | The change the window is about, and the file and line I am at. |
| **Session** | A tmux session that works in a worktree. Named by its machine and its ID. |
| **Setting** | A default of the app that a key overrides for the moment. |
| **Snapshot** | The first message of a live stream: the whole state. |
| **Row** | One line of the inbox: a name that stays, a title, badges, what is attached to it, and the rows under it. A source states it, or the inbox makes it for a change. It is a word of the inbox alone. |
| **Source** | Where the inbox has its data from: a source of rows, as the sessions, or a forge. The inbox lists each with how current it is. |
| **Stack** | A tree of changes, each stacked on the one whose branch is its base. It exists with or without pull requests. |
| **State** | A hash of what a diff holds, which names that diff. |
| **Subject** | One thing of a feature that a client looks at closely, with a live stream of its own: for review, one change. Following it is how the app says that its review screen is open. |
| **Store** | Something that keeps the roots of one aggregate for a feature, behind a contract of that feature: it loads, saves and removes whole roots. |
| **Strip** | The one line above the code with everything about the change that is not code. |
| **Suggestion** | The lines a comment would put in place of the ones it is on. |
| **Summary** | What review holds of every open pull request that concerns me. |
| **Thread** | A conversation on a line, a range of lines or the change as a whole. Open, resolved or outdated. komrade's own. |
| **Undo history** | The steps I can take back in the app: each an operation and its inverse. In memory, per window, lost on quit. |
| **Unread** | A head of a change that holds commits its read mark does not, or a change without a read mark. It is worked out, and never kept. An item says it as its read state, for the head that the follower of the inbox counts. |
| **Verdict** | What a review decides: comment, approve or request changes. |
| **Verdict event** | What review states when I finish a review: `ChangeReviewed`, with its verdict, about one change at one head. |
| **Viewed mark** | A file I marked as viewed, kept with a hash of its patch. |
| **Workflow** | The phases an issue goes through in the factory, later. With the orchestrator, a production line. |
| **Workspace** | Where komrade keeps what it must not lose: the stores of every feature. On one machine, in SQLite for now. |
| **Workspace context** | The one trait that defines the stores of every feature. The composition root writes it and picks what is behind each store. |
| **Worktree** | A directory on one machine with one branch of a repository checked out. Named by its machine and its path. |
