# The daemon, tmux and the mesh

komrade runs sessions in tmux, in the workspaces of my projects and in plain directories, on any number of machines.
This document describes how that runs: what a daemon is, how a session lives in tmux, how HQ shows its terminal, how a machine makes true what is bound to it, and how machines find and trust each other.

Some of it exists today.
What does not is marked *Target.*
The concepts are in [the fleet's domain](../domains/fleet.md), [the workspaces' domain](../domains/workspaces.md) and [the sessions' domain](../domains/sessions.md); this document says how they run.
What an agent in a session is to komrade, its hooks and its status, is in [agents, hooks and status](agents.md).

## Status

Built:

- **Sessions in tmux.**
  Every session is a tmux session on the default server, named after its address, and a free one after its name or its directory.
  Session commands live under `komrade session`.
- **The daemon as a per-user service.**
  `komrade daemon` runs one per machine and per user, as a launchd agent or a systemd user unit.
  The CLI reaches it over a Unix socket, and its HTTP port binds to `127.0.0.1`.
- **The picker.**
  `komrade session pick` lists the worktrees and the sessions of the machine, as the live states of the daemon say them.
- **The lobby.**
  Removing the session I am in, with `komrade session rm` or `komrade stop`, drops me in the picker instead of closing my terminal.
  See [removing a session](#removing-a-session-and-the-lobby).
- **[The terminal of a session in HQ](#a-terminal-in-hq)**, for the sessions of this machine.
- **[An active and an idle daemon](#active-and-idle)**, with the polling that I start and stop.
- **Two machines pair.**
  Every daemon has a key, `komrade machine pair|add|list|rm` let one daemon reach another, and a machine that is reached can be asked whether it is there.

Target: everything else in this document.
The daemon gets its roles from the fleet directory, a machine reconciles what a hub on another machine binds to it, and daemons speak the control plane to each other.
The order is in [the plan](../plan.md), phases A and F.

## The daemon

*Target, on what is built.*

A daemon runs as its own user, like tmux, and never as `root`.
There is one per machine and per user, so two users on one machine run two daemons.
`komrade daemon install` runs it as a launchd agent or a systemd user unit.
Stopping, restarting or removing the service ends the daemon alone: the tmux server and its terminals go on, on Linux by `KillMode=process`.
A service whose daemon ends is started again after five seconds, on and on, so a daemon whose disk is away for a while comes back by itself.
Only one whose archive a later komrade wrote ends for good on Linux, by an exit code of its own, 65: it would end in the same way each time.
launchd knows no such code, and starts it again all the same.
A stop has one end for all that it still waits for, 17 seconds after the daemon was told to: launchd kills a service that takes 20.

On Linux, systemd ends the services of a user after the last logout, with the terminals that the daemon opened, and starts them at the next login.
`loginctl enable-linger` keeps them running.
komrade does not switch that on: when it is off, `komrade daemon install` says so, with this command, and when it cannot be known, it says nothing.

| It listens on | For | Who may connect |
|---|---|---|
| A Unix socket, `daemon.sock` in the runtime directory, mode 0600 | The clients of its machine: HQ, the picker, the CLI, the menu bar item, and `komrade hook` in the sessions it runs. The whole [control plane](control-plane.md). | The user who owns the daemon. File permissions are the authentication, and a session adds [the token it was started with](agents.md#who-asks). |
| The mesh, when `[daemon] relay_url` is set | Other daemons of the fleet. | The machines of the [trust list](#trust-and-pairing). |
| A TCP port, `127.0.0.1:5667` unless `--listen` says otherwise | Health alone, `GET /api/health`: whether the daemon is up, active or idle. | Anyone on the machine. It has no authentication, so nothing else is served there. |

- **Only the socket and the mesh prove who asks.**
  No feature is mounted on the TCP port.
  Today the issues and the workflow of the old factory are still served there, next to health, until [the old factory leaves](../plan.md#d6-the-old-factory-leaves).
- **`GET /api/health` is for whoever watches the daemon from outside**, such as a script or a monitor, and the socket serves it too.
  It only reads, and asking it is no activity.
  Komrade's own clients take the health from [the control plane](control-plane.md#the-health-of-the-daemon).
- **The CLI never goes over the network to its own daemon.**
- **The daemon builds none of its parts.**
  `komrade_daemon` assembles what a binary hands it: `komrade daemon` hands it tmux, git and the stores on disk, and `komrade_dev` hands it seeded ones in memory.
- **It routes the events of its features.**
  One exhaustive `match` in `komrade_daemon` says which input of which feature each event becomes, and which [journal](../domains/journal.md) entry.
  See [events](events.md).

### Three roles

Every machine runs the same daemon.
What it does depends on what the [fleet directory](../domains/fleet.md#the-fleet-directory) says of it, and `komrade_daemon` mounts a part for each role the directory gives it.

| Role | When | What it mounts |
|---|---|---|
| Hub of a factory | The directory names this machine as the factory's hub. | The factory's state, with one writer: the workspaces of its projects and their placement, its Walkie Talkie, its orchestration and its reviews, all kept in [the archive](../domains/reviewing.md#the-archive). |
| Machine | Always. | The reconcile loop for what the hubs bound to this machine: clones and worktrees. Its sessions, in tmux, with their agents, in every place. Its status and its sessions, reported to each hub whose workspaces it hosts. |
| Home of a Komrade | The directory names this machine as the Komrade's home. | The Komrade: its home directory with its memory, its mailbox, its triggers and its home session. |

- **A role comes and goes with the directory.**
  When an entry names this machine, the part is mounted; when the entry names another machine, the part stops and its state stays in the archive.
  Moving a hub's state to another machine is not designed yet.
- **One machine can hold every role.**
  With one machine, which is where the plan starts, the laptop is the hub of every factory, the machine of every workspace and the home of every Komrade.
- **A client's request goes to the role that answers it.**
  A client talks to the daemon of its own machine, its **home**.
  An operation that concerns a factory whose hub is another machine is passed on to that hub, and so is one that concerns a project of it; see [one protocol, two transports](#one-protocol-two-transports).

### Active and idle

The daemon is active while HQ or the picker is open, and for `[daemon] idle_after` after that, 15 minutes by default.
It is active that long too after it started, or was told to start.
What counts is who follows review, whoever opens a change of it, and a refresh, which HQ also asks for when its window comes to the front.

- **An active daemon keeps everything current, also with nothing open**: it watches git in the worktrees, searches the projects for new ones, and asks the forges when something [says that I look](sources.md#where-a-clock-is-involved).
- **Told to start, it asks them at once, and every five minutes too**, for `idle_after` from then and while nothing is open.
- **An idle daemon rests**, and asks no forge anything by itself.
  It searches the directories of the projects every five minutes all the same, on its own disk: `komrade workspace list` reads that.
- **Told to stop, it rests at once**, also while HQ is open, until a client is opened, I open another change, I refresh or I start it.
  That outlives a restart of the daemon while no client is open.
  HQ that is open when the daemon starts again opens its streams again by itself, which counts as opening a client and ends the stop.
- **GitHub can be switched off on its own**: see [a forge that is switched off](../domains/changes.md#a-forge-that-is-switched-off).

It still reconciles, delivers mail and wakes Komrades: those are not reads, and a factory runs by itself while I am away.
The feature `fleet` says whether it is active or idle, and whether it polls GitHub, as [the health of the daemon](control-plane.md#the-health-of-the-daemon), and following that is no read.
The menu bar item follows the health, and its menu starts and stops the polling and switches GitHub off and on.
The daemon carries that to review, whose rows and forges then work or rest: neither feature names the other.
It also shows [how many agents wait for me](../domains/questions.md#how-i-notice).
*Target*: it shows all that needs me, also the gates and the failed checks.

#### Where that is kept

Whether I told the daemon to stop, and whether GitHub is switched off, is in its [archive](../domains/reviewing.md#the-archive), `archive.db`, in one row.
A choice is kept before the daemon answers it.
When it cannot be kept, it holds until the daemon stops, and a warning in the log says that it is forgotten then.
When the row cannot be read, the daemon starts and polls everything, a warning says why, and the row stays until I choose again.

Until version 3 of the archive it was a file, `polling.toml` in komrade's data directory, which is what [`v0.1.0`](../plan.md#a0-releases) reads and writes.

- **A daemon takes the file over once**, in [the step](../domains/reviewing.md#the-version-of-the-archive) that gives the archive its row, as it does [the sessions](../domains/sessions.md#where-the-records-are).
- **A file that cannot be read, or holds no choice, never keeps the daemon from starting**: I make the choice again in one click.
  It is read once more after a moment, because a daemon may have been writing it, and never after that.
  Then nothing is taken over, and the daemon polls everything, as `v0.1.0` does with such a file.
  One warning in the log names the file, and says that GitHub is polled until I switch it off again.
- **The file stays as it is.**
  Nothing writes or removes it, so a `v0.1.0` that I go back to finds my choice of the moment of the upgrade.

## tmux

A session is a tmux session with my shell, in the directory of its [place](../domains/sessions.md#its-place), on the machine's default tmux server: a workspace, the home of a Komrade, or a plain directory for a free session.

- **One tmux session for each session**, named after its address in an order that tmux lists well: `komrade/fix-inbox/claude` for `claude@komrade/fix-inbox`.
  Two panes of HQ then never fight over one tmux session's current window.
  Tom decided it on 2026-12-11: see [settled](../open-questions.md#by-tom-on-2026-12-11).
- **A tmux session that komrade starts says what it is**, in its options: its place, the project and the workspace or the Komrade, and the session's name.
  Today it says its directory and that komrade started it, and once it was renamed also the ID of its session.
  Its name is only what it is listed as.
  This replaces `@komrade_worktree`, which named a directory.
- **A directory and a name reach tmux as they are**, also with a `#` in them, which tmux reads as the beginning of a format there.
  komrade escapes it at the one place where such a value becomes an argument.
- **The session keeps running while I am elsewhere**, detached or disconnected, and with no daemon running.
  Killing that tmux session, or the tmux server, ends it.
- **tmux has ten seconds to answer a command**, but for one that waits for me: a question in a popup, and a terminal that I attached to.
  Then the command is given up, and what it was to do is not known: it may have been done.
  So no session counts as gone because tmux was slow, and one whose end is not known stays.
  A command that may start the server has sixty seconds, because the server reads my configuration first.
- **A tmux that hangs is asked one thing until it answers**, and every other command waits ten seconds for that and is not sent.
  Many commands in its queue would have macOS say that no server runs, and the next `tmux new-session` would start a second one in its place.
  The question also ends when the server is gone, and then a start makes a new one.
- **It is an ordinary tmux session**, so it shows up in `C-b s` next to my own, and I attach to it from any terminal.
- **The screen lives in tmux**, so the machine reads it without attaching, and can type a line into it from outside.
  The picker's preview reads it. An agent CLI with no hooks would get its mail as [one typed line](agents.md#how-mail-reaches-an-agent), which is in no step yet.

### An agent inside the shell

An agent is started inside my shell, never as the session's own process.

- **The session's first process is my shell.**
  When a session starts with an agent, komrade types [one line](agents.md#starting-an-agent) in that shell once it reads what is typed, and the shell runs the agent as if I had typed it.
  `ps` says whether the shell is in front, and has ten seconds for that: after them it is not known, and nothing is typed.
  So my own configuration of the shell counts, such as a `PATH` that it sets, and `Ctrl-Z` comes back to a prompt.
  When the agent exits, the session is at my shell prompt, in the same directory, and its status is none.
- **`komrade agent <cli>` starts an agent in a session that has none.**
  I type it at the prompt, and it runs in the foreground of my shell.
- **Only an agent komrade started has hooks and an address.**
  An agent CLI that I start by hand, with its own name, runs as it would anywhere: komrade sees a process in front, and nothing more.
  See [starting an agent](agents.md#starting-an-agent).
- **Nothing is typed into my shell after that.**
  What is typed is the first line of a session that komrade starts, for its agent or its command, and never one in a shell that I use.
  A line is typed into an agent's prompt only for an agent CLI with no hooks, and only while it is idle.

### Sessions I started by hand

- **A tmux session that I started in a workspace's directory is listed with that workspace, and is not part of it.**
  The machine finds it by the directory of its first pane, and reports it next to the workspace's sessions.
  It goes on when the workspace is archived or removed.
  It has no agent that komrade started, so it has no status from hooks.
- **A tmux session in no workspace's directory is not komrade's**, unless komrade started it as a [free session](../domains/sessions.md#the-free-session).
  The picker lists it apart, with a preview of its pane, as it does today, next to the free sessions.

### Opening a session

Opening is one operation, wherever it is asked from:

- inside tmux: `switch-client -t <name>`;
- outside tmux: `tmux attach -t <name>`;
- in HQ: a [tab](#a-terminal-in-hq);
- when the workspace has no session: start a terminal session in it, then open that;
- when the tmux session is gone and its directory is there: start it again in that directory, then open it.

A session on another machine is opened through the mesh, as [a terminal in HQ](#a-terminal-in-hq) is.

### Removing a session, and the lobby

Built.
`komrade session rm` ends a session in a workspace alone, and the workspace stays.
A free session that a worktree was made for takes it along.

- **Removing a session with its worktree refuses first, then removes the worktree, then ends the tmux session, and forgets the session last.**
  It refuses when work would be lost and I did not force it.
  `komrade session rm` may run inside the very tmux session it ends: the daemon does the work, and goes on without it.
  A daemon that is killed on the way leaves the session in the list, and never a tmux session that no session has.
- **Removing the session I am in drops me in the lobby.**
  Before the session ends, every terminal window of mine that shows it is switched to the lobby, `komrade-lobby`, a tmux session komrade owns, so the terminal stays open.
  A client that a [tab of HQ](#a-terminal-in-hq) draws ends with the session.
  Removing a session from anywhere else sends nobody to the lobby.
  Ending a session through the daemon drops me there too, when the request says that I am in that session.
  So does removing or archiving the workspace I am in.
- **The lobby says which workspaces are unfinished**, on a line above the picker: each that was not made, archived or removed, with the reason, and then each that komrade is at.
  `komrade stop` ends with its tmux session, before the worktrees go, so nothing else would tell me that one stayed.
  The line follows the daemon, is gone when nothing is unfinished, and is cut off where the window ends: `komrade workspace list` says all of it.
- **The lobby runs the session picker.**
  komrade starts the lobby when it is not there, and it ends when the picker does.
  After I pick a session the client is already there, and after I quit the picker the client detaches and the window closes, as quitting does.
  When no daemon answers, [the picker stays](../domains/sessions.md#the-picker), says why, and offers me a shell.
- **In the target the lobby is a [free session](../domains/sessions.md#the-lobby) of komrade's own.**
  It has no agent, and it is not listed.
- **The lobby's status line says what happened, in character.**
  It is two lines high, since the picker fills the screen: the masthead of the shift (morning, afternoon, evening or night, by the hour where I am), one of a few messages about the removed session (`Komrade, the session gmq/fix-foo has been liquidated. ☭`), the slogan of the day, the same all day, and how many sessions started that day are still in the registry.
  komrade keeps no record of removals and does not count lines, so the lobby says nothing of either.
  The words are chosen without IO, from the moment that the CLI or the daemon hands in.
- **`komrade stop` removes the session I am in and drops me in the lobby.**
  It refuses outside tmux and in a tmux session that is none of komrade's.
  Stopping a session from inside it is the intent, so nothing is asked when no work would be lost.
  When uncommitted changes or unpushed commits would be, it asks in a tmux popup over my client, which needs no terminal of its own, so `! komrade stop` works from an agent: `y` stops it anyway, anything else spares it.
  A question that got no answer, as when another popup is open over my client, ends nothing, and the command says so and fails.
  `komrade stop -f` asks nothing.
  In a workspace it removes the workspace too, and the question also names the other sessions there with an agent that works: the session ends, the worktree goes, and the other komrade sessions in it end as well.
  When the workspace is the clone itself, the clone stays, and the session alone ends.
- **Both open git at the worktree of the session they remove**, not where they run, so an agent that left its worktree, or a session of another repository, is removed from its own repository.
- **Killing a session by hand still closes its window**, `C-b x` among them: the lobby is komrade's, not a tmux setting such as `detach-on-destroy`.

### The seam

`komrade_pty` declares a terminal runtime as a contract: the backend that starts and finds sessions, and the handle of one.
`komrade_tmux` implements it over the default tmux server.
Where I sit is a contract next to it, `Seat` of `komrade_session`, and it says what I want and not how tmux does it: show me this terminal, take everybody from this one to that one, ask me this over that one.
`komrade_tmux` implements that too, because the clients that show a session are its own.
Its commands run without the variables that it is told to drop, and the binary `komrade` names those that make a command [one of an agent](agents.md#who-asks): the first tmux command starts the server, which hands its environment to every shell after that, so a server that komrade started from the shell of an agent would make each new shell of mine speak as that agent.
komrade cannot do that for a server that an agent starts itself, by typing `tmux`: the shells of that one ask as the agent.
`komrade_machine` uses them to start, end, attach to and type into a session, and the binary says that they are those of tmux.
`komrade_machine` is the terminal runtime behind the contract `Terminals` of `komrade_session`: the sans-IO core decides what to start, attach to, type or end, `komrade_machine` does it, and no feature names tmux.
Another runtime would be another backend and another seat behind the same contracts.

## A terminal in HQ

Built, for the sessions of this machine.
*Target*: a session on another machine, in HQ and with `komrade attach`.

HQ is one more tmux client.
A tab of HQ shows one session: the session's machine runs an attach to it, and HQ draws the bytes with a terminal emulator.

```mermaid
sequenceDiagram
  participant HQ as HQ, tab of a session
  participant Home as my daemon
  participant M as the session's machine
  participant T as tmux
  HQ->>Home: follow the terminal of claude@gmq/kafka-4-upgrade, with the size of the pane and whether HQ is in front
  Home->>M: the same stream, over the mesh
  M->>T: attach, in a PTY of its own
  T-->>M: bytes of the screen
  M-->>Home: bytes
  Home-->>HQ: bytes
  HQ->>Home: keys, and the size or being in front when that changes
  Home->>M: the same
  M->>T: written to the PTY, resized
```

- **The terminal of a session is a subject of the feature [`sessions`](../domains/sessions.md#the-terminal).**
  Its stream is a [byte stream](control-plane.md#byte-streams): bytes come out, keys and the size go in, and none is lost.
  On my own machine the stream is on the Unix socket, and for a session elsewhere my daemon follows the same stream on that machine over the mesh.
- **The session's machine runs the attach.**
  Each follower has one of its own: a PTY with `tmux attach` in it, with the size of that follower, for as long as it follows.
  Two panes on one session are two attaches, and closing one leaves the other alone.
  A follower that lost its stream follows again, and tmux draws the whole screen for the new attach.
  HQ never runs tmux itself, so a session on another machine and one on mine are drawn the same way.
- **A follower that reads slowly holds back its own attach.**
  tmux sees a slow client, as it does with a slow terminal window, and the session and its other clients go on.
- **HQ draws with a terminal emulator.**
  `komrade_hq_terminal` turns the bytes into a grid and gpui draws it.
  The emulator is `alacritty_terminal`, under Apache-2.0, and no other crate names it.
- **tmux's status line is part of what is drawn**, for now.
- **Quitting HQ detaches.**
  The attach ends, the session runs on, and `tmux attach` from a shell still reaches it.
- **The window I am in always fits.**
  A pane in HQ and a terminal window on the same session are two clients, each with its own size, and the session has one size for both.
  While HQ is in front, its attach has a say over that size: the session fits the pane, until I use another client that shows it.
  While HQ is behind, its attach gives way to my terminal windows, and the pane shows the session cut off or with room to spare.
  When no terminal window is open, the session fits the pane also then.
- **HQ says which of the two holds with the size, in the view of its stream**, and says it again when it comes to the front or goes behind.
  The attach stays open, and tmux does the sizing: its `window-size` option stays at `latest`, the default.
- **`komrade attach <address>` does the same from a shell.**
  A local session switches or attaches the tmux client; a session on another machine opens the stream through my daemon and puts my terminal in raw mode.

## The machine reconciles

Partly built: for the workspaces whose hub is this machine.
*Target*: what a hub on another machine binds to it.

The hub says what should be, and the machine makes it true.
The model is Kubernetes', through the kibernetika crates, and none of its runtime: no containers, no cluster, no node, no scheduler process.

- **What a hub keeps is resources.**
  A workspace has a spec and a status, in the shape of `kibernetika_apimachinery`: metadata with finalizers, a spec that the hub writes, a status that one writer reports.
  See [the workspaces' domain](../domains/workspaces.md).
  Its sessions are no resources of the hub: the machine that runs them keeps them, for the feature [`sessions`](../domains/sessions.md).
- **The hub binds a workspace to a machine once.**
  The binding is part of its spec, written when the workspace is placed, and never changed: the worktree is on that machine, so the workspace does not move.
  What picks the machine for `anywhere` is [open](../open-questions.md#what-picks-the-machine).
- **Each machine runs one loop.**
  `kibernetika_controller_runtime` runs it: level-triggered, nudged when what is bound to the machine changes and when a session ends, and every few minutes.
  It compares what the hubs bound to this machine with what is there, and acts.
- **What the loop does is decided sans-IO.**
  `komrade_workspaces` takes what is bound and what was found, and says what to do; `komrade_workspaces_git` does it.
- **The loop starts no session.**
  Once a workspace is made, [the host](control-plane.md#starting-a-workspace-with-its-session) asks its own `sessions` for the first session.

| What is bound | What the machine finds | What it does |
|---|---|---|
| A workspace whose worktrees were not all made yet | No clone of one of its repositories | Fetches a clone. |
| A workspace whose worktrees were not all made yet | No directory, or not every worktree | Makes the directory, with one worktree for each repository, on the workspace's branch. |
| A workspace that got [another repository](../domains/workspaces.md#adding-a-repository) | No worktree of that one | Makes it, next to the others, on the workspace's branch. |
| A workspace that was made | No directory, or not every worktree | Makes nothing: I [deleted it by hand](../domains/workspaces.md#what-was-cut-off). Reports what is missing. |
| A workspace | Its directory and worktrees | Nothing. Reports each worktree's branch and stack. |
| A workspace, just made | Its directory and worktrees | Says so to the host, which [asks `sessions` for the first session](control-plane.md#starting-a-workspace-with-its-session): my shell, a command, or the agent. |
| Nothing | A worktree below the directory of a project | Reports it as discovered, and does nothing more. It is a workspace once I adopt it. |
| A workspace being removed | Its worktrees | Refuses when work would be lost, or another git repository would go with one, except at the paths that the consent of the removal names. Then has `sessions` end its sessions, and only once they ended removes the worktrees, then its finalizer. |

`sessions` finds the tmux sessions of the machine by itself: one in a workspace's directory that komrade did not start is listed with that workspace, and it reports each as live or down, with the status of its agent.

- **The machine alone writes the status.**
  It says what is there: the directory, and each worktree with its branch and its stack.
  `sessions` says the same of each session: whether it is live, and what its agent is doing.
  Nothing of it is kept: tmux, git and the file system are the truth, and the status is found again after a restart.
- **A worktree is found, never kept.**
  A worktree I made by hand, which the machine finds below the directory of a project, is stated as discovered.
  Once I adopt it, the hub keeps it as a workspace bound to this machine, under the name I set or the one komrade proposed.
  The worktrees per layer of a stack that exist today are discovered the same way, and those I adopt are linked as parent and child from their base branches.
  The [directory of a project](../domains/workspaces.md#its-directory) on a machine is where it looks, and nowhere else.
- **A machine that is off is shown as it last was.**
  Its workspaces are greyed in HQ, with since when, and nothing new is placed on it.
  Its tmux sessions run on if the machine does; when it is back, the loop finds them and reports again.

## The mesh: iroh

Daemons talk to each other over [iroh](https://iroh.computer).

- Every daemon has an ed25519 keypair, `secret.key` in its data directory.
  Its public key is its machine ID, so there are no addresses to manage.
- iroh uses QUIC with holepunching and falls back to relays, so machines behind NAT connect without port forwards or a VPN.
- QUIC streams are independent, so a busy terminal never stalls other traffic.
- Traffic is end-to-end encrypted; relays only see ciphertext.
- The relay is the `iroh-relay` that `[daemon] relay_url` names; the machines of a fleet use the same one.
- A daemon without `relay_url` is local: it has no key, joins no mesh, connects to no machine and none connects to it.
  Its fleet is its own machine, and it is the hub of every factory.

There is no SSH in the architecture.
iroh already provides identity, encryption and reachability, and a second trust system would have to be kept in sync.

Two crates share the work:

- `komrade_mesh_protocol` holds what two daemons say before they trust each other, and how a stream is opened and framed, written as bytes with postcard.
  It knows nothing of iroh.
  It replaces `komrade-protocol`.
- `komrade_mesh` is the only crate that knows iroh: the key of a daemon, the trust list, pairing, and streams of bytes to a machine by its name.
  It replaces `komrade-net`.

Only daemons are on the mesh.
A client, such as HQ or the CLI, reaches the daemon of its own machine, and that daemon reaches the others for it.

## Without the internet

The fleet is for my own machines, and it keeps working when the internet does not.

The relay that `[daemon] relay_url` names is my own, and it runs on the home network.
Machines at home find each other through it and connect to each other with nothing outside the house involved.
Trust is the trust list on each machine, which never needed the internet.

So the mesh stays as it is.
Everything in these specs works on my machines and the network between them, and a forge adds pull requests and checks when it can be reached.

## Trust and pairing

iroh provides identity, not authorization.
Each daemon keeps a trust list and rejects unknown keys at connection time.

What is built, pairing by ticket:

1. `komrade machine pair` on the new machine prints a short-lived, single-use ticket containing its machine ID, its relay URL and a pairing secret.
   It lasts ten minutes, also when the machine sleeps meanwhile.
2. `komrade machine add <name> <ticket>` on another machine connects and proves the secret.
   The new machine then lets the adding machine in, and knows it under its host name (`inbound` in its `machines.toml`).
   The adding machine knows the new machine under `<name>` as one it reaches (`outbound`), and does not let it in.

Trust goes one way today, as with ssh: adding a devbox on a laptop lets the laptop reach the devbox, not the devbox the laptop.

- A daemon starts when its relay does not answer, and serves before it has joined the mesh.
- It exits with an error when `relay_url` is set and is not a URL, or when its list of machines cannot be read.
- When it cannot join the mesh for another reason, it runs without it and refuses what concerns machines.

The feature `fleet` pairs, adds, lists and removes a machine, and says how this machine stands on the mesh: see [the machines of the fleet](control-plane.md#the-machines-of-the-fleet).

### One trust list

*Target, and proposed.*

Proposed: one trust list for the fleet, mutual, in place of one-way trust per pair.
See [the open question](../open-questions.md#one-trust-list).

- **A machine is paired once, to the fleet.**
  The ticket flow stays: `komrade machine pair` on the new machine, `komrade machine add <name> <ticket>` on any machine of the fleet.
  The machine that adds it writes it into the [fleet directory](../domains/fleet.md#the-fleet-directory), with its key.
- **Every member trusts every machine in the directory**, both ways.
  A hub on the minipc reaches the devbox it placed a workspace on, and the devbox reaches the hub to report, with no second pairing.
- **The directory spreads over the mesh.**
  Every machine holds a copy, and the later write of an entry wins.
  Removing a machine is an entry too, so every member stops trusting it once its copy has the removal.
- `machines.toml` becomes this machine's copy of the directory's machines.

Installing and starting the daemon on a machine is my job.

## One protocol, two transports

*Target, and proposed.*

Proposed: daemons speak the control plane to each other over the mesh, with the same operations and live streams that clients speak on the Unix socket.
See [the open question](../open-questions.md#the-control-plane-over-the-mesh).
It replaces what these specs said before: that the control plane stays on one machine, and that daemons speak `komrade-protocol` to each other.

- **The asking machine is the one who asks.**
  An operation that arrives over the mesh has the machine as its actor, proved by its key.
  When my daemon passes on an operation of mine, it says so: the actor is me, by way of my machine.
- **`komrade_control_mesh` serves and reaches the control plane over `komrade_mesh`.**
  On the serving side it is one more listener of the same features; on the asking side it is a client of the control plane whose transport is a stream to a machine by its name.
- **`komrade_mesh_protocol` holds pairing and how a stream is opened.**
  A stream says which feature, operation, live stream or subject it carries; what flows in it is the control plane's own JSON, or a terminal's raw bytes.
- **`komrade_mesh` is the only crate that knows iroh.**
  Each operation and each followed stream is a QUIC stream of its own.

What travels that way:

- a home daemon passes an operation on to the hub of the factory it concerns;
- a home daemon follows the live streams of every hub for its clients, and merges them into what it shows me, each part with since when;
- a machine reports its status to each hub whose workspaces it hosts, and follows what each binds to it;
- a hub hands a message to the machine where its recipient's mailbox is, until that machine says it has it;
- a reader of the [journal](../domains/journal.md#the-fleet) asks each daemon for the entries after a number;
- the terminal of a session on another machine.

Events never cross machines as events.
Between machines travel state, mail and the journal read from a number; see [events](events.md).

## Code between machines

Each machine keeps its own clones and creates worktrees locally.
A branch travels by being pushed to the forge and fetched on the other machine.
The forge is the only channel through which code moves to be worked on, which is why a workspace and a pull request are joined by [repository and branch](../domains/workspaces.md#repository).
Review reads every diff in clones of its own, on the machine I review on.
A diff that a daemon sends to another one is for reading: it is shown, and never applied.

## Who talks to whom

| From → To | Channel | Carries |
|---|---|---|
| HQ, the picker, the CLI, the menu bar item → my daemon | Unix socket, the [control plane](control-plane.md) | Every feature: operations, live state, subjects such as a change or the terminal of a session |
| `komrade hook` → its machine's daemon | Unix socket, the control plane, with the session's token | What the agent does, and the mail it is handed. See [agents](agents.md). |
| My daemon → every hub | The mesh, the control plane | My operations on a factory, passed on; the live state of each factory, followed |
| Hub ↔ machine | The mesh, the control plane | What is bound to the machine, one way; its status and the live state of its sessions, the other |
| Hub ↔ hub | The mesh, the control plane | Mail between addresses of two factories, handed over until it has arrived |
| Hub ↔ a Komrade's home | The mesh, the control plane | Mail to and from the Komrade; the Komrade's operations on the factory |
| My daemon → the machine of a session | The mesh, a subject stream | The terminal of the session: bytes one way, keys and size the other |
| My daemon → every daemon | The mesh, the journal's operation | The entries after the number it holds |
| Any daemon ↔ any daemon | The mesh, `komrade_mesh_protocol` | Pairing, and the fleet directory |
| Daemon → GitHub | `komrade_github`, with my login | Pull requests, for review: asked when someone looks, and every five minutes after I started the polling. A merge that I ask for is sent, and no review. |
| Daemon → Forgejo, later | Its adapter, with a token | Pull requests |
| Daemon → the git of a forge | `git fetch`, into review's own clones and the clones of workspaces | Commits |
| Feature → feature, in one daemon | The [event bus](events.md), routed by `komrade_daemon` | What happened: a session that stopped, a task that became ready, a verdict |
| Machine ↔ machine, code | The forge | Branches |

Machines talk only in these ways: never does one reach into another's tmux, files or git.

## What is still to build

The order is in [the plan](../plan.md).

- **Phase A** builds the model on one machine: the fleet of one with its directory, workspaces with their git adapter, the feature `sessions` over the session and machine crates that stay, `komrade_daemon`, the clients on the control plane, and the terminal in HQ.
  All of these are there.
- **Phase F** builds the fleet: one trust list, the control plane over the mesh, machines that report and reconcile, hubs on other machines, mail across machines, attach from anywhere, and one journal of the fleet.

Nothing between them depends on a second machine: an address names no machine and every factory has a hub from the start, so phase F moves hubs and work to other machines and redoes nothing.
