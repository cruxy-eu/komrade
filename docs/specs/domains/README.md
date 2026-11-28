# Domains and concepts

Each document in this directory describes one district from the [town plan](../townplan/README.md) and the concepts it owns.

| Document | Concepts |
|---|---|
| [Pull requests, local changes and the inbox](pull-requests.md) | Pull request, Summary, Stack, Position, Checkout, Local change, Inbox, Reason, Group, Watching, Forge adapter, Feed, Delivery |
| [Reviewing](reviewing.md) | Mark, Read mark, Reviewed mark, Viewed mark, Content, Diff, File, Hunk, Line, New, Thread, Anchor, Suggestion, Outdated, Review, Draft review, Local review, Verdict |
| [Fleet](fleet.md) | Machine, Mesh, Home, Forge, Repository, Worktree, Session, Project, Overview, Fleet view |
| [HQ](hq.md) | Selection, Panel, Focus mode, Command palette, Command, Keymap, Setting, Recently opened, Connection |

The first two documents are one district, Review.
Feature, Operation, Answer, Live stream, Snapshot, Change, Resync, Revision, Run and Follower belong to the [control plane](../architecture/control-plane.md).
The composition root and the mount belong to the [architecture](../architecture/README.md#the-daemon-hosts).

## Glossary

| Term | Meaning |
|---|---|
| **Anchor** | What a thread keeps of the place it was written on: the commit, the file, the lines and their text. Review places the thread on a new diff from it. |
| **Answer** | What an operation returns when it worked. Each operation has its own. |
| **Below** | A pull request that one of mine is stacked on. It is in the inbox so the stack is whole, and it is never unread. |
| **Change** | A message of a live stream that says what one thing is now. |
| **Checkout** | A branch of a repository that a worktree in my fleet has checked out, with its machine, its worktree and its session as labels. |
| **Command** | A named action of the app. A key, a click and an entry of the palette run the same one. |
| **Command palette** | The search field over actions, pull requests and places to go, opened with `⌘K`. |
| **Content** | Everything about one pull request that a summary leaves out: description, commits, files, checks, threads and timeline. Fetched when the pull request is opened. |
| **Daemon** | The komrade process of one machine. It manages the fleet of sessions and hosts the control plane. |
| **Delivery** | What a feed hands review: the summary of every open pull request of one repository. |
| **Diff** | The files of a pull request as hunks of lines. |
| **Draft review** | A review I have not finished. Review keeps it until I do. |
| **Feature** | A named part that a daemon mounts on its control plane, with its own operations and its own live state: `review`, later `sessions`. |
| **Feed** | The contract through which pull requests reach review. The adapter of each forge fills it, by polling or by webhooks as it chooses. |
| **Fleet** | Every machine I run sessions on, with its sessions and worktrees. |
| **Fleet view** | What a daemon knows about its whole fleet at one moment. |
| **Focus mode** | The window with nothing but the strip and the code. |
| **Follower** | A client that has the live stream of a feature open. A feed works while its feature has one. |
| **Forge** | A place where repositories and their pull requests live: GitHub, a Forgejo. Named by its host, which is the host in a repository's name. |
| **Forge adapter** | The crate that speaks to one kind of forge for review: its feed, its content and what I write to it. |
| **Group** | The part of the inbox that belongs to one repository, shown under the name of its project. |
| **Home** | The daemon of the machine the desktop app runs on. The app talks to it alone. |
| **HQ** | The desktop app, `komrade_hq`: where I oversee the fleet, its sessions and their pull requests. |
| **Inbox** | What I can review: the pull requests of my checkouts, everything stacked on them, what is below them, and my local changes. |
| **Live stream** | The connection over which a feature sends its state: a snapshot first, and changes after it. |
| **Local change** | The work on a checkout's branch that has no pull request yet: unpushed commits and uncommitted changes included. Read from the checkout through git. |
| **Local review** | A review of a local change. Review keeps it, and it never goes to a forge, also not when a pull request is opened later. |
| **Machine** | A computer that runs a komrade daemon. |
| **Mark** | What review remembers about me and one pull request: read, reviewed, viewed. |
| **Mesh** | The machines that reach each other, over iroh. |
| **Mine** | A pull request whose head is the branch of one of my checkouts. |
| **Mount** | Putting a feature on the control plane of a daemon. |
| **New** | A line or a file that was not part of the pull request at my reviewed mark. |
| **Operation** | One request to a feature, with one answer or one error. |
| **Outdated** | A thread whose lines are changed or gone in the diff as it is now. |
| **Overview** | Everything on one machine in one read, which its daemon serves to the session picker. It stays as it is. |
| **Panel** | A part of the window that a key shows or hides: the inbox, the file tree, the overview. |
| **Position** | Where a pull request sits in its stack: `2/4`. |
| **Project** | A named set of directories on one machine. Local to that machine. |
| **Pull request** | A request to merge one branch of a repository into another. Named by its repository and its number. |
| **Read mark** | The head commit a pull request had when I last read it. |
| **Reason** | Why a pull request is in the inbox: mine, stacked or below. |
| **Recently opened** | The pull requests I opened last, listed once more on top of the inbox. |
| **Repository** | A project's code on a forge, the same from every machine: `github.com/cruxy-eu/komrade`. Its host says which forge it is on. |
| **Resync** | A message of a live stream that brings the whole state again, to a client that fell behind. |
| **Review** | What I say about a pull request or a local change at one commit: comments, a text and a verdict. The district that holds all of this has the same name. |
| **Reviewed mark** | The head commit at which I last finished a review. |
| **Revision** | A number that rises with every change of a feature's state. The later one is the newer state. |
| **Run** | One life of a daemon, from start to stop, with a random ID. A revision means something in the run that gave it. |
| **Selection** | The pull request the window is about, and the file and line I am at. |
| **Session** | A tmux session that works in a worktree. Named by its machine and its ID. |
| **Setting** | A default of the app that a key overrides for the moment. |
| **Snapshot** | The first message of a live stream: the whole state. |
| **Stack** | A tree of open pull requests, each stacked on the one whose head branch is its base. |
| **Stacked** | A pull request that builds on one of the inbox, and that no checkout of mine has. |
| **Strip** | The one line above the code with everything about the pull request that is not code. |
| **Suggestion** | The lines a comment would put in place of the ones it is on. |
| **Summary** | What review holds of every open pull request: what a row and the strip need. |
| **Thread** | A conversation on a line, a range of lines or the pull request as a whole. Open, resolved or outdated. A forge holds the ones of its reviews, and review holds the local ones. |
| **Unread** | A pull request without a read mark, or whose head commit is another one than its read mark names. |
| **Verdict** | What a review decides: comment, approve or request changes. |
| **Viewed mark** | A file I marked as viewed, kept with a hash of its patch. |
| **Watching** | Review asks the feed of a forge for a repository because one of my checkouts names it. |
| **Worktree** | A directory on one machine with one branch of a repository checked out. Named by its machine and its path. |
