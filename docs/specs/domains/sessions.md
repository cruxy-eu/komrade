# Sessions

A session is a tmux session with my shell, in a directory, on one machine.
It is what I work in, what an agent runs in, and what a tab of HQ shows.
It lives in a workspace, in the home of a Komrade, or in neither.

This document describes the district "Sessions": sessions, their places, agents, their status and their terminals.
What a workspace is, and how it holds its sessions, is in [workspaces](workspaces.md#the-sessions-of-a-workspace).
How an agent is started and how its status is learned is in [agents, hooks and status](../architecture/agents.md).
How a session lives in tmux is in [the daemon, tmux and the mesh](../architecture/fleet.md#tmux).

## The model

```mermaid
erDiagram
  MACHINE ||--o{ SESSION : "runs"
  WORKSPACE |o--o{ SESSION : "is the place of"
  KOMRADE |o--o| SESSION : "is at home in"
  SESSION ||--o| AGENT : "may run"
  AGENT ||--|| STATUS : "has"
```

| Concept | Example | Was |
|---|---|---|
| Session | `claude@komrade/fix-inbox` | The other half of a session: its tmux session and its prompt, one per worktree. |
| Its place | `komrade/fix-inbox`, `yuri`, or none | The worktree of a session. |
| Free session | `notes`, on `laptop` | New. A tmux session in no worktree was none of komrade's. |
| Lobby | `komrade-lobby` | Unchanged. |
| Agent | Claude Code, Opus, a brief | The agent command of a session. |
| Status | `working` | New. |

## Session

A session is a tmux session with my shell, in a directory.
Its identity is its place and its name: `claude@komrade/fix-inbox`.

- **A place has several sessions, or none.**
- **A session is always a plain shell.**
  An [agent](#agent) is what may run in it.
  A session with no agent is a terminal of my own, and HQ and the picker call it a terminal.
- **A session runs on one machine, and never moves.**
  A session of a workspace runs on the machine of its workspace.
- **Its name is unique in its place, and the machine that starts it hands it out.**
  A workspace is on one machine, so that machine is the one writer of the names of its sessions.
  It is the name I gave, or the agent CLI it was started with, `claude`, or `terminal`, with a number when it is taken: `claude-2`.
  A Komrade that sits in a workspace has a session under its own name: `yuri`.
- **A session keeps its name when its agent changes.**
  A session started as `terminal` that later runs Claude Code is still `terminal@komrade/fix-inbox`.
- **A workspace has a main session**: the one that I named last, else the one its dispatch started, and else the first one that an agent ran in.
  The one its dispatch started comes with [orchestration](../plan.md#phase-d-orchestration).
  It takes the mail addressed to the workspace.
  `sessions` holds which one it is, on the machine of the workspace.
  `komrade session main <session>` names one, also one that no agent ran in: the mail waits there for its first agent.
  When the one that I named ends, the one that I named before it is the main one again, and else the first one with an agent.
  An older terminal that begins its first agent later takes over nothing.
- **A main session stays the main one while its record cannot be read.**
  The mail to its workspace waits then, and goes to no other session, unless I name one.
  A daemon that starts in that state does not know of it, and takes the next one.
- **It keeps running with nothing attached**, and with no daemon running: tmux holds it.

How a session lives in tmux is in [the daemon, tmux and the mesh](../architecture/fleet.md#tmux).
Each session is a tmux session of its own, named by its project, the [folders](workspaces.md#folders) of its workspace, its workspace and its name, `komrade/fix-inbox/claude`: Tom decided it on 2026-12-11 (see [settled](../open-questions.md#by-tom-on-2026-12-11)).

| As a terminal, a session is | Means |
|---|---|
| Live | Its tmux session runs. |
| Down | Its tmux session is gone, and its directory is there. Opening it starts it again, in the same directory. |
| Unreachable | Its tmux session is gone, and its directory cannot be looked at: its disk may be missing. It is neither opened nor pruned. |
| Gone | I ended it, or its workspace was archived or removed, which ends it [also when its agent works, once I agreed](workspaces.md#the-life-of-a-workspace). |

### Its place

A session lives in one of three places, and its place never changes, but for one case: when I adopt the [worktree](workspaces.md#made-by-komrade-or-adopted) a free session runs in, it becomes a session of that workspace.

| Place | Example | It starts in | Its address |
|---|---|---|---|
| A [workspace](workspaces.md#workspace) | `claude@komrade/fix-inbox` | The directory of the workspace. | `session@project/workspace` |
| The home of a [Komrade](komrades.md#its-home-session) | `yuri` | The home directory of the Komrade. | The name of the Komrade. |
| None: a free session | `notes`, on `laptop` | A plain directory, of no workspace and no home. | None. |

- **A session names its place, and reads nothing of it.**
  It holds the name of its workspace or of its Komrade, and its directory.
  `sessions` never asks the feature `workspaces` or the feature `komrades` anything: the host routes what they tell each other.
- **Its place follows from its directory when it is not kept.**
  The host tells `sessions` which directory is which place, and a session in one of them, or below it, has that place.
  That place is then kept with the session, so whoever reads the record knows it, also without a daemon.
  Until it is kept, the daemon goes by what the host told it, and tries again, ever longer apart up to a minute.
  Keeping a place changes nothing else of the record but a name that is taken there, and never brings back one that was removed meanwhile.
  A session that a worktree was made for is in a workspace only when that worktree is the workspace, and not when it lies somewhere below one: its worktree is then still its own.
- **A session that comes along when a worktree is adopted keeps the name of its running tmux session until its terminal is started again.**
  Tom decided it on 2026-12-22.
  The new name is kept before that terminal starts, so one that tmux starts late is still the session's, and it gets no second one.
  Its tmux session is then named after its place, and it takes its name by the rule for every session: the one I gave it, else that of the agent CLI it runs, else `terminal`, with a number when it is taken.
  Until then its name is what that tmux session is called, and so is its address, `fix-inbox@komrade/fix-inbox`, so its agent has mail and speaks as itself from the moment of the adoption.
  A name that no address can hold, such as `Fix_Inbox` or `1234`, or that another session of the workspace was given, gives none until the session is renamed or its terminal is started again.
  No record says yet which agent CLI a session runs, so today `fix-inbox` becomes `komrade/fix-inbox/terminal`, and a second session of that workspace becomes `komrade/fix-inbox/terminal-2`.
- **A session that comes into a workspace gets another name when its own is taken there.**
  An agent that is started before the daemon knows its workspaces is a free session `claude`, and once they are known its workspace may have a `claude` already.
  The one that was there keeps its name and its address, and the one that comes is `claude-2` from the moment its place is kept.
  Until then it has no address, so two sessions never have one address.
- **A session of a workspace is listed under it**, in HQ, in the picker and in the CLI.
- **A home session is the Komrade's own.**
  Its wakes run there, one after the other: see [its home session](komrades.md#its-home-session).

### The free session

A free session is a session in a plain directory, of no workspace and no Komrade.
Tom: "free sessions will usually just be terminal sessions".

- **Its identity is its machine and its name.**
  Its name is unique on its machine: `notes`.
- **A free session has no address, and gets no mail.**
  Nobody can write to it, and it sends no mail.
- **An agent can run in it, with a status.**
  komrade starts that agent with its hooks and a token, and no address: its hooks report its status, and carry no mail.
- **It belongs to no project and no factory**, so no hub keeps anything of it, and it has no change in the inbox.
- **It is listed apart, under the projects**, in HQ and in the picker, next to the tmux sessions that komrade did not start.
- **`komrade session start` in a plain directory starts one.**
  See [the CLI](../cli.md#sessions).

### The lobby

The lobby is a free session of komrade's own: the tmux session `komrade-lobby`, which runs the picker.
Removing the session I am in drops me there, so my terminal stays open: see [removing a session, and the lobby](../architecture/fleet.md#removing-a-session-and-the-lobby).

- **komrade starts it when it sends me there**, and it ends when the picker does.
- **It has no agent and no status.**
- **It is not listed.**
  Nothing is done in it but picking.
- **Its name is its own**, also while it does not run: no other session is called `komrade-lobby`.

### What the picker and HQ list

What opening does is what the picker and the CLI do.
HQ [opens the workspace](hq.md#the-tabs-of-a-workspace) with a tab for each session, and starts nothing by itself.

| What there is | Is listed as | Opening it |
|---|---|---|
| A workspace with no session | The workspace, with no session under it. | Starts a terminal session in it, and attaches. |
| A workspace with a terminal | The workspace, with a terminal under it. | Attaches to the terminal. |
| A workspace with an agent | The workspace, with the session under it, its agent and its status. | Attaches to that session. |
| A workspace with several sessions | The workspace, with each session under it. | Attaches to the session I select, or to the last one I used. |
| A tmux session I started by hand in a workspace's directory | With that workspace, named as its tmux session is. It is not part of it. | Attaches to it. |
| A free session | Apart, under the workspaces, by its name, with its agent and its status when it has one. | Attaches to it. |
| A tmux session that komrade did not start, in no workspace's directory | Apart, under the workspaces, with a preview of its screen. It is not komrade's. | Attaches to it. |
| The lobby | Nothing. | |

- **A tmux session that I started by hand in a workspace's directory is listed with that workspace, and is not part of it.**
  Archiving or removing the workspace leaves it running.
  Tom decided it on 2026-12-23: "only sessions that are part of the workspace" end with it.
  komrade started no agent in it, so it is a terminal until I start one there with `komrade agent <cli>`.
  The live state lists it with its place and with no ID, because komrade keeps nothing of it.
  Its tmux name, its place and its directory are enough to show it.
  Over the control plane `open-terminal` opens one and `read-terminal` reads its screen, both by its tmux name.
  The picker uses both.
- **A home session is listed with its Komrade**, in the place Komrades of HQ.

### The picker

`komrade session pick` follows the live states of `fleet`, `workspaces`, `sessions` and `review`, and everything it does is an operation of one of them.
It reads no directory, no record and no tmux session itself.

- **It opens at once, and stays current.**
  Its rows are what the daemon knows at that moment, and rows come, move and go after that: its title says that worktrees are looked for, or looked for again, until [that search](workspaces.md#how-a-worktree-is-found) ends.
  The pull requests and the sizes of the build directories come in after them.
- **The row of a session has a sign of [what its agent does](#status)**, in front of how its terminal stands: `◐` works, `?` waits for me, `!` blocked, `✗` failed, `✓` done, `·` idle.
  A session with no status has none, and so has one whose terminal is unknown or whose directory cannot be reached.
  The signs move no row: the order of the picker does not follow them.
- **The cursor and the marks stay on their rows when rows move.**
  When the daemon starts again and does not list them yet, no row is selected and nothing happens to the marked ones, until they are there or the search ended without them.
  A key that would work on the row says so.
  Until I press a key in the list the cursor is on the first session or worktree.
- **What I type goes where I began to type it.**
  `n` always opens the dialog, also when the row or the whole list is not there yet: the dialog then waits for the place of the session, and says so when there is none, as for a tmux session in no project.
  When nothing was listed, the place is the worktree that the picker was opened in, or else the first project of the list once the search ended.
  I did not choose that project, so the first `enter` only names it, and the second starts the session.
  A dialog, a question and the search stay open whatever comes in.
  When the worktree that a new session was to start next to is gone, it starts next to another one of its group, and without one the dialog keeps my text and says so.
  A question that comes by itself is answered by `Y` or `esc`, and by nothing that I may be typing.
- **When what I chose fails, the picker is there again**, as it was, with the reason.
  So it is for a worktree that was still listed and is gone.
  A session that was made and did not open is opened by the next `enter`, and not made twice.
  What I typed while no picker was there is dropped.
- **What the daemon does not say within two seconds is said to be missing**, and the picker goes on waiting for it.
- **What it has stays when a stream breaks.**
  Its title then says that it may be old, and a line above the keys why, until the daemon is back.
- **Without a daemon it says so, and does nothing else.**
  As a command it closes at any key and fails with the reason.
  In the lobby it goes on trying, because closing it may close the last tmux session in my terminal.
- **In the lobby `s` gives me my shell**, whatever the daemon says.
- **A worktree with no session opens as a plain shell**, and no session comes of it.
  Such a row stands for the shell that it opens: the one that komrade started there, or else the one that was used last.
  Every other tmux session there is listed with the tmux sessions.
- **`d` on a session takes the worktree that was made for it, and no other.**
  A workspace, and a directory that the session was handed, stay, and the question says so.
- **`d` on a worktree removes it when nobody adopted it.**
  Of a workspace it says that `komrade workspace rm` removes it.
  `D` on a clone removes the clone, once I typed its name.
- **`d` loses nothing, and `D` whatever is there.**
  What the daemon reports and is no loss, as another repository in the worktree whose work is all on its remote, `d` agrees to without a word.
- **A tmux session that I started goes on when its worktree goes**, and the question says which ends and which runs on.
- **What `M` marked is checked again before its worktree goes.**
  `M` marks every row whose branch was merged, as far as the daemon knows, and a colleague may have opened another pull request since.
  So the picker sends `check-pull-requests` after I agreed.
  A row whose branch has an open pull request stays, and so does one whose last was closed.
  When a forge gives no answer, the picker says why and asks whether these rows go all the same.
  A row that I marked by hand is not checked.
- **Closing it while something is removed is asked about once**, since the daemon may answer with a question, and nobody would send the next step.
  Only the end of a session whose directory stays needs no such step.

## Agent

An agent is an agent CLI, such as Claude Code, with a model and a brief, running in a session.
It is the session's occupant, or the session has none.

- **An agent has hooks only when komrade started it, and the session's address when the session has one.**
  komrade starts it as the first thing of a new session, or when I type `komrade agent <cli>` in a session.
  An agent CLI that I start by hand in my shell is unknown to komrade: the session stays a terminal.
- **When the agent exits, the session stays**, at the shell prompt.
  Its status becomes none, but done and error stay until I looked, and an agent can be started in it again.
- **An agent is resumed where its CLI can resume.**
  When the terminal of a session starts again, its agent goes on with the last conversation, over my shell.
  `komrade agent <cli> --resume` does the same in a terminal that runs.
  What happens when it cannot is in [resuming](../architecture/agents.md#resuming).
- **Nothing is ever typed into my own shell.**
  Mail to a session with no agent waits until one starts there.

There are no agent definitions: no role and no list of skills.
A worker is an agent CLI, a model and a brief, and its skills come from its repositories and from my setup.

## Status

The status of a session follows its agent.

| Status | Means |
|---|---|
| Working | A turn of its agent runs. |
| Blocked | Its agent cannot go on without me. It says on what: a permission, a question that it asked me in its terminal, or a login. |
| Done | Its agent's turn ended, and I have not looked at the session since. |
| Error | Its agent's turn failed, and I have not looked at the session since. |
| Idle | Its agent's turn ended and I looked, or I stopped it, or it started and has had no turn yet. |
| None | No agent runs in it, or komrade does not know what it does, as of one that I started by hand. It is shown as nothing. |

The lists say it in words: `works`, `blocked`, `waits for you` when it is blocked on a question, `done`, `failed`, `idle`, or nothing.
[HQ](hq.md#cards) leaves `idle` out, and `komrade session list` and `komrade workspace list` say it.
What counts as looking is in [agents, hooks and status](../architecture/agents.md#status).

- **A status is live state, and never kept.**
  The machine of the session learns it from the agent's hooks, or from its terminal, and `sessions` states it.
  Where each status comes from is in [agents, hooks and status](../architecture/agents.md#status).
- **A session whose machine does not answer shows its last status, greyed**, with since when.

A workspace has a **roll-up** of the statuses of its sessions, which is the dot on its row:

| Roll-up | When one of its sessions is |
|---|---|
| Needs me | Blocked, or error: its turn failed and I have not looked. |
| Done | Done: its turn ended and I have not looked. |
| Working | Working. |
| Quiet | Anything else, or it has no session. |

- **The first that holds is the roll-up**, from the top of the table down.
- **The roll-up is also the default order of the workspaces of a project**: needs me first, then done, then working, then quiet, pinned ones above all.
- **The inbox works the roll-up out**, where it lists the sessions under the row of their workspace: see [what the sessions state](changes.md#what-the-sessions-state).
  Neither `sessions` nor `workspaces` knows the other, so neither can.

## The terminal

The terminal of a session is a stream of bytes: the subject `terminal` of the feature `sessions`.
HQ follows it as it follows a change, and a [tab](hq.md#the-tabs-of-a-workspace) draws it: see [a terminal in HQ](../architecture/fleet.md#a-terminal-in-hq).

- **Bytes come out, and my keys and the size of the pane go in.**
- **The machine of the session runs an attach for each follower**, in a PTY of its own, and ends it when that follower leaves.
- **An attach is no terminal window of mine.**
  Showing a session in my terminal never takes it, and ending a session that I am in sends it to no lobby: it ends with its session.
  Any komrade on the machine can tell it from my windows, because tmux holds which of its clients are such.
- **It shows its own session, and no other.**
  When something sends its client to another session, `C-b s` or a script of mine, or tmux when a session ends, the attach ends within a second.
  It does so too when `C-b C-z` suspends its client.
  It says why it ended: the session ended, the session goes on without it, or it could not be shown and why.
- **Following starts nothing.**
  A session whose terminal is down says that it ended, and `start-terminal` starts it again.
- **A follower who is slow holds the terminal back**, and no byte that tmux wrote is lost.
  Meanwhile tmux may skip what changed on the screen, and then draws it as it is.
- **A session fits the window that I am in.**
  Whoever follows says whether its size counts, and can change that at any time.
  HQ says so while it is in front, and then the session has the size of its tab at once.
  Behind another window it does not count, and my other terminal has its size back before I type anything there.
  A tab that does not count is cut off, or has room to spare, while any terminal window of mine is attached to tmux, also to another session.
- **A session on another machine is the same stream**, which my daemon follows on that machine over the mesh.
- **Following a terminal ends nothing when it stops.**
  The session runs on in tmux.
- *Assumed*: **closing its tab in HQ is only that**: HQ stops following, and the session runs on without a tab.
  Ending a session is `end-session`, a command of its own.
- **`open-terminal` still shows a session in my own terminal**, from the picker, from the CLI and as "Open in my terminal" in HQ.
- **A session that starts with a command of mine runs it first**, and is my shell after that.
- *Assumed*: **an agent that starts for an issue or a pull request gets its text as its first message**, unless I switch that off.
  It is the first message of the agent in [`start-session-with-agent`](#what-the-feature-serves), and it is not typed into a terminal.
  `komrade start '#88' --agent claude` does so, as [agents, hooks and status](../architecture/agents.md#starting-an-agent) says, and so does [the dialog of HQ](hq.md#the-first-session).

## Where the records are

The record of each session is in the [archive](reviewing.md#the-archive) of the daemon, `archive.db`, one row for each.
Only the daemon reads and writes it: every client asks the daemon.

Until version 2 of the archive, each session was a file, `sessions/<id>.toml` in komrade's data directory, which is what [`v0.1.0`](../plan.md#a0-releases) reads and writes.

- **A daemon takes the files over once, all or none.**
  It happens in [the step](reviewing.md#the-version-of-the-archive) that gives the archive its sessions, in one transaction, so an archive of version 2 has them and never takes anything over again.
  Each session keeps its ID and the name of its terminal, so the tmux sessions that run are found again.
- **They are read once the archive is locked**, and only when that step is taken.
  An older daemon no longer runs then, as it would have [`komrade.db`](reviewing.md#the-move-from-workspacedb) open.
  That lock holds back daemons alone: the commands and the picker of `v0.1.0` write the files themselves, and take no lock.
  A session that one of them starts or ends at that very moment is taken over or not.
- **When the directory or a file in it cannot be read, the daemon does not start.**
  It names what it could not read, the archive has the version it had, and the next start tries again.
- **A file that is read and is no session is read once more after a moment**, because `v0.1.0` may be writing it.
  When it still is none, it is left out, and is never tried again.
  One warning in the log names all such files, with why, and how many sessions were taken over.
- **The files stay as they are.**
  Nothing writes or removes them, so a `v0.1.0` that I go back to finds the sessions of the moment of the upgrade.
- **Nothing is carried between the two after that.**
  A session that I start in the later komrade is not in the files, and one that I end there is still in them.
  What I start or end after I went back to `v0.1.0` is in the files alone.
  A tmux session that runs and has no record in the komrade I use is listed as one that komrade did not start, and a record whose tmux session ended is shown as down.
  When I went back [as described](reviewing.md#the-version-of-the-archive), with `archive.db` moved away, the next upgrade takes over the files as they are then.

## What the feature serves

The feature `sessions` is mounted on every machine, for the sessions that machine runs.
Its crates are `komrade_sessions_api`, `komrade_sessions_server` and `komrade_sessions_client`, over `komrade_session`, the sans-IO core that decides, `komrade_archive_sqlite`, which keeps the records, and `komrade_machine`, the terminal runtime that carries out what the core asks: see [the crate layout](../architecture/crates/sessions.md).

| It serves | As | Built |
|---|---|---|
| Showing a session, or a tmux session that komrade did not start, in my terminal | The operation `open-terminal`. | Yes. |
| Starting the tmux session of a session again, shown to nobody | `start-terminal` | Yes. |
| Showing my shell in a directory, with no session, or starting it shown to nobody | `open-terminal`, `start-shell` | Yes. |
| Starting a session in a place and a directory, with an agent or with none | `start-session-with-agent`, `start-session` | Yes. |
| Handing the command that becomes the agent of a new session what it starts with, once | `take-agent-start`, from `komrade agent` | Yes. |
| What a session proves with that it asks, and who asks | `take-session-token`, `who-am-i` | Yes. |
| Ending one, renaming one | `end-session`, `rename-session` | Yes. |
| Forgetting the sessions whose directory is gone, of those I saw | `prune-sessions` | Yes. |
| Starting an agent in a session | `start-agent` | Not yet. |
| Naming the main session of a workspace | `set-main-session`. It is refused to a session: an agent could draw the mail of a workspace to itself with it. | Yes. |
| What a hook reports | `report-agent`, from `komrade hook` and `komrade agent`, with the session's token | Yes. |
| What is on the screen of a session, or of a tmux session that komrade did not start | `read-terminal` | Yes. |
| The sessions of the machine, each with its place, its name, whether it is live, its branch, its prompt, when it started, its agent and its status, and whether it is the main one | Its live state, followed. | Yes. Of its agent it says the CLI, the status and since when. |
| The tmux sessions of the machine that komrade did not start, each with its place, its directory, its windows and whether a client shows it | The same live state. | Yes. |
| The terminal of one session | The subject `terminal`. | Yes. |

The names of the operations are not final.
Those that are built are described in [the control plane](../architecture/control-plane.md#sessions).

- **`start-session` starts a session in a directory that is there**, and makes no worktree.
  It takes the prompt that the session is started for, and no branch: a branch says that a worktree was made for the session, and that worktree goes when the session is removed.
- **`start-session` takes a command too, which is typed in my shell.**
  It is one line: a line break or another control character in it is refused, as each would be a key that I press.
  It has 16,000 bytes at most, because tmux takes no more than 16,384 in one command.
  It is typed as it is and once, in the pane that the session started with, whatever my terminal shows by then.
  The shell stays when the command ends.
- **The command waits until the shell reads what is typed**, which may take seconds with a configuration of its own.
  Until then the terminal itself would show the line, and the shell once more.
  tmux does not say when that is, so three things are asked: that the terminal of the pane hands on each key as it comes, as a line editor wants it; that the shell itself is in front there, and no program that it started; and that the pane is not in a mode of tmux, as while I scroll back.
- **What I type in the terminal meanwhile is dropped.**
  Otherwise it would stand in front of the command and run with it, and no key empties the line in every shell, with the keys of vi too.
  So tmux takes no key for that pane until it types the command, in one step, and at most the ten seconds after which nothing is typed.
  The status line of the terminal says so meanwhile, and is then again as I configured it; a session with a status line of its own keeps that, and says nothing.
  The terminal opens again whatever ends meanwhile, the daemon and my own window included: before tmux drops a key, its server is told to take them again fifteen seconds later, and that needs nobody else.
- **A question that the shell's own configuration asks can still get the command.**
  I cannot answer it before those ten seconds are over, and in zsh, where a program that asks is waited for, nothing is typed then.
  bash and fish run such a program in their own process group, where nothing tells it from a job in the background, as `sleep 1000 &` leaves one.
  So a program there only delays the command, by two seconds from when everything else is ready, and a question that stands longer than that gets it.
  When the shell itself asks by single keys, as `read -k` in zsh does, nothing tells that from its line editor: the first letter of the command answers, and the shell runs the rest.
- **A command that could not be typed ends nothing.**
  The session stays with its shell, and the refusal, `command-not-started`, says which session that is and why.
  So it is after ten seconds with a shell that never reads each key, such as `dash`, which has no line editor.
  So it is too when my shell is started by another one that waits for it, as `fish` at the end of a `.bashrc`, unless it is started with `exec`.
- **A command that may have been typed is not called "not started".**
  When tmux does not say in time whether it was typed, or its answer cannot be read, the refusal is `command-not-known`: the command may run.
  Whoever asked is told to look in the terminal first, as typing it again could run it twice.
- **A start that tmux does not answer in time is not known, and never "not started".**
  So is one whose answer cannot be read.
  The refusal, `not-known`, says so, and the session stays on the list: with its terminal when that started after all, and then with my shell alone.
  Nobody starts another one by themselves, because there could be two.
- **A rename that tmux does not answer is not known, and never "not renamed".**
  The refusal is `not-known`: its tmux session may have the new name already.
  It is the same when the tmux session was listed and is not there any more as it is renamed: a rename from before may have come through.
  The session keeps its old name and its terminal, so I can safely rename it again.
- **`start-session-with-agent` takes an agent in place of a command**: its CLI, a model, and what it is told first.
  How that reaches the agent is in [starting an agent](../architecture/agents.md#starting-an-agent).
  A session with an agent and no name is called after its CLI, `claude`.
  The answer comes once the agent starts, and a session whose agent did not start stays with its shell, as with a command.
- **The command is not kept**: a session that is started again gets a plain shell.
  An agent goes on [where it was](../architecture/agents.md#resuming).
- **Until the old factory leaves, a session can have a worktree made for it, which goes with it.**
  `komrade session start` asks for one in a repository, also below the directory of a project: the worktree is listed there as discovered, and I may adopt it.
  It is made next to the checkout around the directory I am in.
  `komrade stop` and `komrade session rm` ask that it goes with its session.
  Both are [operations of their own](../architecture/control-plane.md#the-worktree-of-a-session), which leave in [step D6](../plan.md#d6-the-old-factory-leaves).
- **The worktree of a workspace never goes this way.**
  The daemon asks the workspaces right before it removes a worktree, and keeps it when it is one, holds one, or is the clone of one, and when that is not known.
- **A made worktree stays while tmux does not say which terminals run**, because its session could not end then.
- **Nothing is lost with a made worktree that I did not agree to.**
  What it holds is looked at as for [a workspace](workspaces.md#removing-a-worktree), before anything ends: files that are not committed, commits on no remote, another repository in it, worktrees elsewhere that lose their clone, and what cannot be read.
  Commits that a [merged pull request](workspaces.md#the-life-of-a-workspace) holds are not lost here either, also when no project has the worktree: its forge is asked for five seconds at most, and without an answer they are work.
  The refusal says all of it, and I agree to exactly that.
  It is looked at again at the removal, and what came since is refused again.
  Changed files are only counted, so one that had changed already, and changed once more meanwhile, is not told apart.
- **The live state lists every tmux session that komrade did not start**, also one in no workspace's directory, whose place is `free`.
  It never lists the lobby.
- **A shell in a directory is no session**: it is a tmux session with nothing kept of it, as one that I start by hand.
  `open-terminal` and `start-shell` take the one that is there, and start one when none is.
  Of several the daemon takes one that komrade started for that directory, which says so itself, before one that I started there by hand, and of those the one that was active last. So no client needs to know when one was, and the live state does not say it.
  A session that lives in the directory is none of them.
- **A tmux session that komrade starts says so itself**, for as long as it lives, and one that I started by hand never does.
  That is what lets komrade end the shell of a [worktree that was removed](workspaces.md), and leave mine alone.
- **`end-session` sends me to the lobby when I end the session I am in.**
  Whoever asks says which tmux session they are in and how the lobby starts, because the daemon does not know it.
  From anywhere else, nobody is sent there.
  Archiving or removing the workspace I am in does the same, and my session ends after the others of the workspace.
- **A session whose tmux session does not end stays**, and `end-session` says so: nothing else would say whose what runs on there is, and I can end it again.
  So does one that is pruned, and those after it are not tried.
- **A directory is gone only when that is certain**: it is not there, and the directory above it is, with something else in it.
  Where disks are mounted, as `/Volumes` or `/mnt`, nothing that is missing is certain to be gone, because a disk takes its own directory with it.
  A disk that is not mounted leaves nothing behind, or an empty directory, so a session on it is not pruned, also not by `komrade session prune`.
  One whose directory went together with everything next to it is not pruned for that reason, and I end it by hand.
- **A session whose directory cannot be reached is not stale.**
  `komrade session list` and the picker say `unreachable`, and removing it takes no worktree along.
  While nothing runs in it, it holds up no removal of the directory around it, and whoever started it, as an issue does, gets a new one.
- **The session commands of the CLI use these operations**, and stop when no daemon runs.
  A daemon that is older than the command is said to be so, before anything happens.
  One that gave no answer is told apart from one that does not run: what I asked may have been done.
  So does [the picker](#the-picker).
- **`end-session` leaves the directory.**
  `komrade session rm` asks for the worktree to go too, with `end-session-with-worktree`: it removes the worktree that was made for the session, and leaves a directory that the session was handed.
  It leaves the worktree of a session that is in a workspace too, as one is whose worktree I adopted, and so does the picker's `d` on a session: only the session ends.
- **`komrade stop` in a workspace whose worktree I adopted removes the workspace too.**
  The session ends and the worktree goes, after a question when work would be lost or an agent works in another session of it, and the other sessions of the workspace end as well.
  Tom decided it on 2026-12-23.
  When the workspace holds more by the time I agreed than the question said, I am asked again.
  When its workspace cannot be ended because the daemon does not know it, it names `komrade session rm`, which ends the session alone.
  In a worktree that nobody adopted it removes the session and its worktree, as before.
- **A worktree is not removed with its session while another session lives in it.**
  `komrade session rm` and `komrade stop` refuse, with `--force` too, and say which sessions are there.
  So does the picker, when it deletes a worktree or a clone in which a session lives that was handed its directory.
  When a worktree was made for two sessions, one after the other in the same directory, it is the one of the newest: it does not go with the older one, and an older one that runs holds it up.
- **What a hand on tmux did without the daemon is noticed by looking.**
  Nothing tells the daemon of it, so it reads the records and lists the tmux sessions while someone follows: when they start, after each operation but `read-terminal`, which changes nothing, and every five seconds.
  A look costs one short `tmux` process and one read of the records.
  Such a change is seen about five seconds late at most.
  A look that finds nothing new publishes nothing, and none starts before the one before it ended.
- **What cannot be read takes nothing off the list.**
  When tmux cannot list its sessions, the state of each is `unknown`, never `down`, and the tmux sessions komrade did not start stay listed as they were.
  When the records cannot be read, the list stays as it was.
  One record that this build cannot read is left out, and the log says so once.
  What is known of its agent stays until the session is gone.
  While nobody follows, nothing runs, and looking is no activity of the daemon: an idle daemon stays idle.

- **It names no other feature.**
  What it tells, it tells as [events](../architecture/events.md): a session started, a session ended, the status of a session changed, and the sessions of this machine changed.
- **What it hears, it hears as inputs that the host routes**: which directory is which place, and a workspace was archived or removed, so what was started in it meanwhile ends.
- **It is asked to make what runs in a worktree part of the workspace that it becomes, and answers** once that is kept: see [made by komrade, or adopted](workspaces.md#made-by-komrade-or-adopted).
- **It is asked to end every session of a workspace, and answers**, before the worktrees of that workspace go: see [the life of a workspace](workspaces.md#the-life-of-a-workspace).
  The terminal of each ends first, and then its record goes, so a session whose terminal did not end is still listed.
- **A hub follows it on the machines of its workspaces**, so that orchestration hears a worker that stopped: see [between machines](../architecture/events.md#between-machines).

## Aggregates

### Session

| | |
|---|---|
| **Root** | `Session`, in `komrade_session`. |
| **Identifier** | Its `SessionName` in its place: a workspace, by its `ProjectName`, its folders and its `WorkspaceName`, or a Komrade, by its `KomradeName`. A free session is identified by its `MachineName` and its `SessionName`. |
| **Entities** | None. |
| **Value objects** | Its place and its directory, what it was started with (an agent CLI, a model and a brief, or nothing), the agent CLI it last ran with the id of that agent's conversation, when its first agent ran, when I named it the main session of its workspace, and when it started. |
| **Store** | `SessionStore`, a contract of `komrade_session`, on the machine of the session: load every root, save one, remove one. The [archive](reviewing.md#the-archive) of the daemon fills it: see [where the records are](#where-the-records-are). |

Invariants:

- Its name is there once in its place.
- Its place never changes, but from none to a workspace, when its worktree is adopted.
- A workspace has one main session at most.
  Each session holds when it was named and when its first agent ran, and the main one is worked out of that, so naming one saves one record.
- A free session has no address.

### The key of the tokens

| | |
|---|---|
| **Root** | `TokenKey`, in `komrade_session`: a root of its own, and no part of a `Session`. |
| **Identifier** | None: a machine has one. |
| **Entities** | None. |
| **Value objects** | Its 32 random bytes. |
| **Store** | `TokenKeyStore`, a contract of `komrade_session`: load the key, or none, and save the first one. The [archive](reviewing.md#the-archive) of the daemon fills it. |

Invariants:

- It is made once, on the first start of the daemon, and is never replaced or removed: every [token](../architecture/agents.md#who-asks) that is out would stop to hold.
- One that cannot be read is an error, and never none.

### What is found and not kept

| Thing | Why |
|---|---|
| Whether its tmux session is alive | tmux is where it lives: its machine reads it again when asked. |
| The status of a session | It is live state: its machine works it out from hooks and from tmux, and states it. What a hook leaves [in the runtime directory](../architecture/agents.md#komrade-hook) is no kept state. |
| The roll-up of a workspace | It is worked out from the statuses of its sessions each time, by the inbox. |
| A tmux session that komrade did not start | It is not komrade's: it is listed, and nothing is kept of it. |

## Decided

- A session is a terminal, and an agent is what may run in it.
- `sessions` is a feature of its own, next to `workspaces`, and not a part of it.
  Its three crates, which serve the sessions of a machine and the agents in them, grow, over a sans-IO core, `komrade_session`, a store in the archive, and the terminal runtime, `komrade_machine`.
- A session can live without a workspace: in a workspace, in the home of a Komrade, or free, in a plain directory.
- A free session has no address and gets no mail, and an agent can run in it, with a status.
- Each session is a tmux session of its own, named after its address with the project first: `komrade/fix-inbox/claude`.
  The name of one that is down is taken, too, so a new one gets a number.
