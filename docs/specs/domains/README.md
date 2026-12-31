# Domains and concepts

Each document in this directory describes one district from the [town plan](../townplan/README.md) and the concepts it owns.

| Document | Concepts |
|---|---|
| [Workspaces](workspaces.md) | Factory, Project, Repository, Workspace, Worktree, Stack in a workspace, Address |
| [Sessions](sessions.md) | Session, Free session, Lobby, Main session, Agent, Status, Roll-up, Terminal |
| [Fleet](fleet.md) | Machine, Mesh, Trust list, Fleet directory, Hub, Placement, Home, Fleet view, Forge |
| [The Walkie Talkie](walkie-talkie.md) | Message, Mailbox, Safehouse, Delivery |
| [Questions](questions.md) | Question, Asker, Part, Answered where, Over |
| [Orchestration](orchestration.md) | Mission, Task, Dispatch, Worker, Coordinator, Gate, Board, Tracker |
| [Komrades](komrades.md) | Komrade, Home, Memory, Trigger, Wake |
| [The journal](journal.md) | Entry, Actor, Kind, Fact, Traffic |
| [Changes, stacks and the inbox](changes.md) | Change, Head, Pull request, Summary, Draft, Stack, Position, Inbox, Row, Item, Read state, Last activity, Group, Old, Forge adapter, Feed, Delivery, Review's clone |
| [Reviewing](reviewing.md) | Mark, Read mark, Seen mark, Viewed mark, Content, Diff, New, Review, Verdict, Thread, Anchor, Suggestion, Outdated, Review log, Kept diff, Archive, Store |
| [HQ](hq.md) | Sidebar, Heading, Card, Tab, Pane, Place, Hotline, Briefing, Selection, Panel, Focus mode, Command palette, Keymap, Undo history, Setting, Display options |

The last three documents describe what is built, and the others describe the target.
Each document ends with the aggregates of its district: the root, its identifier, its entities and value objects, its invariants and the store that keeps it.
[Identity](../architecture/identity.md) lists what identifies every entity, and [addresses](../architecture/addresses.md) says how an address works.
Feature, Operation, Answer, Live stream, Snapshot, Resync, Revision, Run and Follower belong to the [control plane](../architecture/control-plane.md).
Event belongs to [events](../architecture/events.md).
The host, its roles and the mount belong to the [architecture](../architecture/README.md#the-host).

## Glossary

| Term | Meaning |
|---|---|
| **Actor** | Who did what an entry of the journal records, and who a request comes from: me, a session by its address, a Komrade, a machine, or komrade itself. |
| **Address** | What names someone who can be written to: `tom`, `yuri`, `komrade/fix-inbox`, `claude@komrade/fix-inbox`. It names no machine and no factory. A free session has none. |
| **Adopted** | Said of a workspace or a session that komrade did not make: a worktree I made by hand, once I adopt it, and a free session that runs in it, which comes along. It is then listed like any other. A tmux session I started by hand is not adopted: it is listed with the workspace whose directory it is in. |
| **Discovered worktree** | A worktree that a machine found below the directory of a project, and that I did not adopt. It is no workspace. |
| **Agent** | An agent CLI, such as Claude Code, with a model and a brief, running in a session of any place, a free one too. A session has one or none. |
| **Aggregate** | A set of things that change together and are kept together, behind one root. Everything outside names the root, and a store loads and saves whole roots, but for the journal and mail, which grow and are kept in parts. |
| **Anchor** | What a thread keeps of the place it was written on: the commit, the file, the lines and their text. |
| **Archive** | Where a daemon keeps what it must not lose: the stores of every feature, in SQLite for now. It was called the workspace. |
| **Attachment** | Something a row of the inbox is about: a session, a worktree, a branch, a pull request, the position of a branch in its stack. |
| **Board** | The tasks of one factory, over all of its projects, in columns: backlog, ready, working, review, done, failed. |
| **Brief** | What an agent is started with, or a worker is handed: the task, its rules, and who to report to. |
| **Briefing** | The screen of HQ on which one question that waits for me fills the window, for what needs a closer look. |
| **Card** | How HQ draws a workspace in its list: its name, its pull requests and its sessions, one line each. |
| **Change** | The work on one branch of one repository. Review knows it while a worktree of a workspace has its branch, or a forge has an open pull request of it. A pull request, a diff, a mark and a review hang off it. A workspace has one for each branch of its stack, in each repository. |
| **Command palette** | The search field over commands, workspaces, sessions and pull requests, opened with `⌘K`. |
| **Coordinator** | Whoever holds a mission and hands out its tasks: me, a session or a Komrade. |
| **Daemon** | The komrade process of one machine. `komrade_daemon` builds it. |
| **Delivery** | For mail: how a kept message reaches its recipient, given what the recipient is doing. For a forge: what a feed hands review, the summary of every open pull request that concerns me there. |
| **Dispatch** | One attempt at a task, by one worker session in a workspace. A task that failed gets another, three at most. |
| **Display options** | The lines in the command palette of HQ that say what the list and the code show: "Changed in", which head counts as unread, whether only items with a pull request are shown, and how the files are drawn. Kept in `hq.toml`. |
| **Draft** | A pull request that is not ready yet. |
| **Entry** | One fact in the journal: its number, its machine, when, who, what kind, about what. |
| **Event** | A fact that a feature states: something that happened in it. The host routes it to the features that react, and to the journal. |
| **Factory** | A name, its projects, the Komrades it employs, the machine its state lives on, and who works its board. Everything belongs to one factory. |
| **Feature** | A named part that a daemon mounts on its control plane, with its own operations and its own live state: `fleet`, `workspaces`, `sessions`, `walkie-talkie`, `questions`, `orchestration`, `komrades`, `journal`, `review`. |
| **Feed** | The contract through which pull requests reach review, as a stream. The adapter of each forge fills it. |
| **Fleet** | My machines, under one trust list. |
| **Fleet directory** | Which machines exist, which factories there are, each with its hub, its projects and its Komrades, and on which machine each Komrade lives. Every machine holds a copy. |
| **Follower** | A client that has a live stream open. Review works on the inbox while it has one, and on a change while that change has one. |
| **Free session** | A session in a plain directory, of no workspace and no Komrade, identified by its machine and its name. It has no address and gets no mail, and an agent can run in it. |
| **Forge** | A place where repositories and their pull requests live: GitHub, a Forgejo. Named by its host. Optional. |
| **Gate** | A decision that waits for a human, with a question and its options. |
| **Folder** | A directory between the directory of a project and a worktree. It groups workspaces, and is part of their address: `0.19` in `platform/0.19/main`. |
| **Group** | The part of the inbox that belongs to one project. |
| **Head** | The commit a change is at. A change has a local head, the commit a worktree on this machine has its branch at, a pushed head, the head of its pull request, or both. |
| **Heading** | A project, or a folder of one, as one path over its cards in HQ's list, with a "+" that starts a workspace there: `platform/0.19`. |
| **Home** | Of a client: the daemon of the machine it runs on, which it talks to alone. Of a Komrade: the machine and the directory it lives in, with its memory. |
| **Hook** | What an agent CLI runs at a moment of its own: a tool starts, its turn ends. komrade installs its hooks for the sessions it starts. They report the status and carry the mail. |
| **Hotline** | The word above the list of HQ that leads to what agents ask me, with how many questions are open. |
| **HQ** | The desktop app, `komrade_hq`. |
| **Hub** | The machine a factory's state lives on, that of its projects included, and the one writer of that state. There is one for each factory. |
| **Inbox** | Review's live state, which HQ's sidebar lists: project, workspace, its stack, its sessions. It maps the rows that workspaces and sessions state and the changes that review knows to items. On the screen of HQ, `Inbox` is a filter on that list: what needs me. |
| **Item** | A row of a group of the inbox, with everything under it: a workspace, its stack and its sessions. It has one read state and one moment of its last activity. |
| **Journal** | A kept, numbered stream of facts, one for each daemon. |
| **Komrade** | A persona that persists: a name, a home with its memory, an agent CLI and model, and triggers that wake it. It belongs to one factory, and works on all of its projects. |
| **Last activity** | The one moment an item last moved, `changed_at`: the newest of a commit here, what its forge says of its pull request, what happened in its session, and later my reviews. My reading is none. |
| **Live stream** | The connection over which a feature sends a state: a snapshot first, and changes after it. |
| **Lobby** | The free session of komrade's own, the tmux session `komrade-lobby`, which runs the picker. Removing the session I am in drops me there. It is not listed. |
| **Machine** | A computer that runs a komrade daemon. |
| **Mailbox** | The mail of one address, kept on one machine. |
| **Main session** | The session of a workspace that takes the mail addressed to the workspace: the one its dispatch started, or the first that an agent ran in, unless I name another. |
| **Mark** | What review remembers about me and one change: read, seen, viewed. |
| **Memory** | What a Komrade keeps between wakes, in its home. komrade never reads it. |
| **Mesh** | The machines that reach each other, over iroh. |
| **Message** | One piece of mail: from an address, to an address, of a type, in a safehouse. |
| **Mission** | An objective that groups tasks, with a coordinator. The name is proposed. |
| **Old** | What a forge, a hub or a machine said before it stopped answering. It is kept and shown, with since when. |
| **Operation** | One request to a feature, with one answer or one error. |
| **Pane** | A part of HQ's main area, with tabs of its own, which shows one of them. |
| **Picker** | `komrade pick`: the inbox in the terminal. |
| **Place** | A screen of HQ that is no workspace: Walkie Talkie, Board, Komrades, Journal, Fleet. |
| **Placement** | Where a workspace runs: anywhere, a machine by name, or a label. Its hub binds it to one machine, once. |
| **Position** | Where a change sits in its stack: `2/3`. |
| **Project** | A name, a directory on each machine, and one or more repositories that are worked on together. It belongs to one factory, and has the workspaces. `[projects.<name>]` in the configuration of a machine is something older, which it replaces. |
| **Pull request** | What a forge knows about a change: its number, its title, its state, its checks, its description. |
| **Question** | Something that an agent wants of me. One in a dialog it does not go on without. All of them are in [one list](questions.md). |
| **Read mark** | The commit I read a change up to: the head I had on the screen. It is on the change. |
| **Read state** | How I stand with what is behind a row of the inbox: `read` or `unread`, with how many things are new when that is known. A field of the row, and no attachment. |
| **Reconcile** | What a machine's daemon does with what is bound to it: compare it with what is there, and act. |
| **Repository** | Code on a forge, the same from every machine: `github.com/cruxy-eu/komrade`. Never a path. |
| **Review** | What I say about a change at one state: comments, a text and a verdict. komrade keeps it. The district that holds changes and reviews has the same name. |
| **Review's clone** | A bare clone of a repository that review keeps itself. Every diff is read there. |
| **Revision** | A number that rises with every change of a feature's state. |
| **Role** | What a daemon is for, as the fleet directory says: the hub of some factories, the machine for what is placed on it, the home of some Komrades. |
| **Roll-up** | The status of a workspace, from its sessions: needs me, done and unread, working, or none of these. The inbox works it out, where it lists the sessions under their workspace. |
| **Row** | One line of the inbox: a name that stays, a title, badges, what is attached to it, and the rows under it. A workspace is a row, and the inbox makes one for a change with no workspace of mine. It is a word of the inbox alone. |
| **Run** | One life of a daemon, from start to stop, with a random ID. A revision means something in the run that gave it. |
| **Safehouse** | A thread of mail: the messages that belong together, and who takes part. |
| **Seen mark** | The state of a change's diff when I last looked it through. |
| **Session** | A tmux session with my shell, in a directory on one machine. Its place is a workspace, the home of a Komrade, or none. It may have an agent in it. With none it is a terminal of my own. `claude@komrade/fix-inbox`. The feature `sessions` owns it. |
| **Skill** | What an agent reads to learn a way of working. komrade ships a few, which teach its CLI. |
| **Snapshot** | The first message of a live stream: the whole state. |
| **Stack** | A tree of changes, each stacked on the one whose branch is its base. One worktree of a workspace may carry one. |
| **Status** | What the agent of a session is doing: working, blocked, waiting, done, idle. A session with no agent has none. The feature `sessions` states it. |
| **Store** | Something that keeps the roots of one aggregate for a feature, behind a contract of that feature. |
| **Subject** | One thing of a feature that a client looks at closely, with a live stream of its own: a change, the terminal of a session, a safehouse, the board of a factory. |
| **Tab** | What a pane of HQ shows of the open workspace: one of its sessions, or Changes. |
| **Task** | A brief with dependencies and a status. komrade's own, and it may link to an issue of a tracker. |
| **Terminal** | What the UI calls a session with no agent in it. Also what a pane of HQ is, and the stream of bytes of one session, a subject of the feature `sessions`. |
| **Thread** | In review: a conversation on a line, a range of lines or the change as a whole. In mail the word is safehouse. |
| **Tracker** | A place where issues live: Linear, GitHub Issues. An optional source of tasks, behind an adapter. |
| **Trigger** | What wakes a Komrade: mail, a schedule, or a kind of event. |
| **Trust list** | The machines of the fleet, by their keys. A machine is paired once, to the fleet. Proposed. |
| **Unread** | Of a change: a head that holds commits its read mark does not, or a change without a read mark. It is worked out, and never kept. An item says it as its read state, for the head that the follower of the inbox counts. Of mail: a message its recipient has not taken. |
| **Verdict** | What a review decides: comment, approve or request changes. It is an event that orchestration hears: `ChangeReviewed`, with its verdict, about one change at one head. |
| **Wake** | One start of a Komrade's work, with a brief built from what triggered it. |
| **Walkie Talkie** | Mail between addresses: kept, typed, in safehouses. |
| **Worker** | The session that a dispatch started, with an agent in it and a task as its brief. |
| **Workspace** | The core unit: one directory on one machine for one piece of work, with a worktree of each repository of its project that it touches. It exists with or without sessions. `komrade/fix-inbox`. |
| **Worktree** | git's: one checkout of one repository, inside a workspace. |
