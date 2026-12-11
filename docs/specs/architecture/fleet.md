# Sessions, machines and the mesh

komrade runs sessions in tmux, in worktrees, on any number of machines.
This document describes that part: what a daemon is, how a session lives in tmux, how machines find and trust each other, and what is still to build before a session runs on another machine.

Most of it exists today.
What does not is marked *target*.
The concepts are in [the fleet's domain](../domains/fleet.md); this document says how they run.

It replaces the machine and transport parts of the former `docs/architecture.md`.
See [what became of it](README.md#what-became-of-docsarchitecturemd).

## Status

Built:

- **Sessions in tmux.**
  Every session is a tmux session on the default server, named after its worktree.
  Session commands live under `komrade session`.
- **The daemon.**
  `komrade daemon` runs one per machine and per user, as a launchd agent or a systemd user unit.
  The CLI reaches it over a Unix socket, and its HTTP port binds to `127.0.0.1`.
- **The overview and the picker.**
  The daemon keeps an overview of the machine's worktrees and sessions fresh while someone reads it, and `komrade session pick` lists it.
- **Machines pair.**
  Every daemon has a key, `komrade machine pair|add|list|rm` let one daemon reach another, and a machine that is reached can be asked whether it is there.

Target:

- A machine reports its sessions and worktrees to the daemons that added it.
- A session starts on another machine, and `komrade attach` reaches it.
- The [fleet view](../domains/fleet.md#fleet-view) becomes a feature on the control plane.
- Later, what runs where is declared once for the whole fleet: [a sketch](#the-declared-fleet-a-sketch).

The order is under [what is still to build](#what-is-still-to-build).

## Vocabulary

- **daemon**: the process, `komrade daemon`; one per machine and per user, managed by launchd or systemd.
- **machine**: a host in the mesh; managed with `komrade machine pair|add|list|rm`.
- **mesh**: the machines that reach each other.
  Reaching goes one way: the machine that adds another reaches it.
- **home**: the daemon of the machine a client runs on.
  A client talks to its home alone.

## The daemon

A daemon runs as its own user, like tmux, and never as `root`.
Two users on one machine run two daemons.

| It listens on | For | Who may connect |
|---|---|---|
| A Unix socket, `daemon.sock` in the runtime directory, mode 0600 | The CLI, the picker, and the [control plane](control-plane.md) with the desktop app. The whole API. | The user who owns the daemon. File permissions are the authentication. |
| A TCP port, `127.0.0.1:5667` unless `--listen` says otherwise | The menu bar item's health probe, and local tools. The API without what decides who may connect to this machine. | Anyone on the machine. It has no authentication. |
| The mesh, when `[daemon] relay_url` is set | Other daemons. | The machines in `machines.toml`. |

- **Only the socket proves who asks.**
  `/api/machines` and `/api/pair` are served there alone, and so is every feature of the control plane.
- **The CLI never goes over the network to its own daemon.**
- **The daemon is active while someone reads its overview.**
  It goes idle once nobody has read it for `[daemon] idle_after`, 15 minutes by default, and then refreshes nothing.
  `GET /api/health` says whether it is active or idle, and whether it polls GitHub.
  The menu bar item shows that, and its menu starts and stops the polling.
- **The daemon builds none of its parts.**
  `komrade-daemon` assembles what a binary hands it: `komrade daemon` hands it the real machine client and the stores on disk, and `komrade-dev` hands it seeded ones.

## tmux sessions

A komrade session *is* a tmux session in the machine's default tmux server.

- Starting a session creates the worktree and a detached tmux session named after the worktree, rooted in it, running the agent or a shell.
- A tmux session that komrade starts says which directory it belongs to, in its `@komrade_worktree` option.
  The shell of a worktree is the session that says so, or else one that says nothing and was started in that directory.
  Its name is only what it is listed as, since every repository has a `main`.
- The session keeps running while I am elsewhere, detached or disconnected.
  Killing that tmux session, or the tmux server, ends it.
- Because it is an ordinary tmux session, it shows up in `C-b s` next to my own sessions.
- The screen lives in tmux, so the machine can read it without attaching: the picker's preview does.

Opening a session is one operation:

- inside tmux: `switch-client -t <name>`;
- outside tmux: `tmux attach -t <name>`;
- if the tmux session is gone: recreate it in the worktree, then switch.

Removing a session refuses first, when work would be lost and I did not force it, then removes the worktree and the session's entry, and ends its tmux session last.
`komrade session rm` may run inside the very tmux session it ends, so a komrade that dies with it has already cleaned up.
When it does, the terminal stays open: before the session ends, every client that shows it is switched to the lobby, `komrade-lobby`, a tmux session komrade owns.
The lobby runs the session picker, and since the picker fills the screen, its status line, two lines high, says what happened in character:
the masthead of the shift (morning, afternoon, evening or night, by the hour where I am), one of a few messages about the removed session (`Komrade, the session gmq/fix-foo has been liquidated. ☭`), the slogan of the day, the same all day, and how many sessions started that day are still in the registry.
komrade keeps no record of removals and does not count lines, so the lobby says nothing of either.
The words are chosen without IO, from the moment the CLI hands in.
komrade starts the lobby when it is not there, and it ends when the picker does: after I pick a session the client is already there, and after I quit the picker the client detaches and the window closes, as quitting does.
Removing a session from anywhere else, or through the daemon, sends nobody to the lobby.
`komrade stop` removes the session I am in and drops me in the lobby; it refuses outside tmux and in a tmux session that is none of komrade's.
Stopping a session from inside it is the intent, so nothing is asked when no work would be lost.
When uncommitted changes or unpushed commits would be, it asks in a tmux popup over my client, which needs no terminal of its own, so `! komrade stop` works from an agent: `y` stops it anyway, anything else spares it.
`komrade stop -f` asks nothing.
Both `komrade stop` and `komrade session rm` open git at the worktree of the session they remove, not where they run, so an agent that left its worktree, or a session of another repository, is removed from its own repository.
Killing a session by hand, `C-b x` among them, still closes its window: the lobby is komrade's, not a tmux setting such as `detach-on-destroy`.

A session can have an `owner`, an opaque key.
Starting again with the same owner returns the same session.
A session runs commands in named windows that keep their output and their exit status.

In code, `komrade-pty` declares the backend and the handle of a session's process, and `komrade-tmux` implements them over the default tmux server.
`komrade-machine` starts, opens, lists and removes sessions over them, and names a new session's branch and worktree from its prompt.
It never names tmux itself.

## Worktrees, projects and the overview

A machine's worktrees are found in its [projects](../domains/fleet.md#project): `[projects.<name>]` in `config.toml`, with `paths` and `aliases`.
`komrade-machine` searches them, and keeps what it found in a cache, so nobody who reads waits for the search.
What it found is a `Workspace`: the projects, each with its name and aliases, the worktrees of every directory that a project's paths matched, and the worktrees in none.
Such a directory only names its project, so the session picker, the overview and review each work out what they call it.

The **overview** is everything on one machine in one read: its projects, each worktree with its branch, its sessions, its build directories and the pull request of its branch, and the tmux sessions komrade did not start.
The daemon serves it at `GET /api/overview`.
`komrade session pick` reads it again every few seconds, and searches the workspace itself when no daemon answers.

The pull request of a worktree comes from `komrade-github`, which asks GitHub from inside the worktree and keeps the last answer per clone.
The daemon keeps that fresh while it is active and polling GitHub is on.

None of this changes for komrade HQ.
Review asks each forge on its own, through [its feed](../domains/changes.md#the-feed), and the two lookups live side by side.
See [what Tom settled](../open-questions.md#by-tom).

## Transport: iroh

Daemons talk to each other over [iroh](https://iroh.computer).

- Every daemon has an ed25519 keypair, `secret.key` in its data directory.
  Its public key is its machine ID, so there are no addresses to manage.
- iroh uses QUIC with holepunching and falls back to relays, so machines behind NAT connect without port forwards or a VPN.
- QUIC streams are independent, so a busy terminal never stalls other traffic.
- What trusted machines speak is one ALPN, `komrade/machine/1`.
- Traffic is end-to-end encrypted; relays only see ciphertext.
- The relay is the `iroh-relay` that `[daemon] relay_url` names; machines that pair use the same one.
- A daemon without `relay_url` is local: it has no key, joins no mesh, connects to no machine and none connects to it.

There is no SSH in the architecture.
iroh already provides identity, encryption and reachability, and a second trust system would have to be kept in sync.

Two crates share the work:

- `komrade-protocol` holds what machines say to each other and how it is written as bytes, with postcard.
  It knows nothing of iroh.
- `komrade-net` is the only crate that knows iroh: the endpoint, the key, the allowlist and pairing.
  It moves the bytes of `komrade-protocol` and does not know what they say.

Only daemons are on the mesh.
A client, such as the desktop app or the CLI, reaches the daemon of its own machine, and that daemon reaches the others for it.

## Without the internet

The fleet is for my own machines, and it keeps working when the internet does not.

The relay that `[daemon] relay_url` names is my own, and it runs on the home network.
Machines at home find each other through it and connect to each other with nothing outside the house involved.
Trust is the allowlist in `machines.toml`, which never needed the internet.

So the mesh stays exactly as it is.
Nothing in these specs changes how machines find, trust or reach each other.

## Trust and pairing

iroh provides identity, not authorization.
Each daemon keeps an allowlist in `machines.toml`, in its configuration directory, and rejects unknown keys at connection time.

Pairing uses tickets:

1. `komrade machine pair` on the new machine prints a short-lived, single-use ticket containing its machine ID, its relay URL and a pairing secret.
2. `komrade machine add <name> <ticket>` on another machine connects and proves the secret.
   The new machine then lets the adding machine in, and knows it under its host name (`inbound` in its `machines.toml`).
   The adding machine knows the new machine under `<name>` as one it reaches (`outbound`), and does not let it in.

Trust goes one way, as with ssh: adding a devbox on a laptop lets the laptop reach the devbox, not the devbox the laptop.
For both ways, each machine adds the other.
What the devbox has to tell the laptop goes over the connection the laptop opened.

- A daemon starts when its relay does not answer, and serves before it has joined the mesh.
- It exits with an error when `relay_url` is set and is not a URL, or when `machines.toml` cannot be read.
- When it cannot join the mesh for another reason, it runs without it and refuses what concerns machines: `/api/machines` answers `503`.

Installing and starting the daemon on a machine is the user's job.

## What is still to build

*Target.*
The fleet has one machine until these exist.
They are the fleet's own work, and [the plan](../plan.md) lists them only where it waits for them: [step 27](../plan.md#27-the-fleet-in-the-inbox) waits for the first two.

1. **A machine reports.**
   `komrade-protocol` gains the report of a machine: its projects, its worktrees with their branch and their [repository](../domains/fleet.md#repository), and its sessions with whether each is alive.
   Review needs nothing more of it: a pull request is the same wherever its session runs.
   A daemon asks every machine it added, and keeps the last report of each.
2. **The fleet view.**
   The merged reports, served to clients as [the sessions feature](control-plane.md#sessions-later).
3. **Sessions on other machines.**
   `komrade session start --on <machine>` starts a session there, and a machine refuses a start beyond its capacity.
4. **Attach from anywhere.**
   `komrade attach <query>` searches the sessions of every machine, with today's matching: ID prefix, directory, branch, words of the prompt.
   A local session switches the tmux client.
   A session on another machine opens a stream over the mesh that carries input and resizes one way and the terminal's bytes the other.
5. **Mirrors.**
   Each session on another machine appears as a local tmux session whose window runs `komrade attach <id>`, so `C-b s` stays complete.

How requests, streams and terminal bytes are framed on the mesh is decided with the first of these.
See [open questions](../open-questions.md#the-machine-protocol).

## The declared fleet, a sketch

*Target, and not designed in full.*
This is where the fleet is heading once sessions run on several machines.
It is recorded so that nothing built before it works against it.

- **I declare what runs where, once, for the whole fleet.**
  From any machine, with the CLI or HQ.
  No file on a machine says what the fleet should do.
- **Three resources**: a `Machine`, a `Session` and a `Factory`.
- **A resource has a spec and a status.**
  The spec says what I want, and I write it.
  The status says what is, and only the machine that runs the thing writes it.
- **Placement.**
  A factory names its machine, and its sessions run there.
  A session of mine names a machine, or says "anywhere", and is bound to one machine once: its worktree is there, so it does not move.
- **Every daemon reconciles.**
  A level-triggered loop compares what is declared for its machine with what is there, and acts: a clone, a worktree, a tmux session, the status.
  That is what `kibernetika-apimachinery` and `kibernetika-controller-runtime` are for.
- **A session started by hand works as it does today**, and its machine declares it.
  The session picker and the overview are not changed.
- **A session names the factory that owns it.**
  With its repository and its branch, that says which factory owns which [change](../domains/changes.md#change), so a [verdict](events.md#verdicts) finds its factory and the factory's machine.
- **A session can be suspended**: its worktree stays, and its tmux session ends until I resume it.
- **tmux in a real worktree is the runtime**, on every machine, and I can attach to it.

Not goals: containers, sandboxes, a Kubernetes cluster, and sessions that move between machines.
Google's AX, an orchestrator that runs agents in containers on Kubernetes, is the comparison.
komrade takes ideas that fit tmux from it, declared resources, suspend and resume, credentials that agents never see, and none of its runtime.

Where the declared state is kept, so that it is there when any one machine is off, is [open](../open-questions.md#where-the-declared-state-lives).

## Code between machines

Each machine keeps its own clones and creates worktrees locally.
A branch travels by being pushed to the forge and fetched on the other machine.
The forge is the only channel through which code moves to be worked on, which is why a worktree and a pull request are joined by [repository and branch](../domains/fleet.md#repository).
A diff that a daemon sends to another one is for reading: it is shown, and never applied.

## Who talks to whom

| From → To | Channel | Carries |
|---|---|---|
| CLI, picker → own daemon | Unix socket, today's API | Sessions, the overview, machines, pairing |
| HQ → own daemon | Unix socket, the [control plane](control-plane.md) | Review, later the fleet view |
| Menu bar item → own daemon | TCP on loopback | Health, and what to poll |
| Daemon → daemon | The mesh, `komrade-protocol` | Pairing and reachability today; reports, starts and attach later |
| Daemon → GitHub | `komrade-github`, with my login | Pull requests, for the overview and for review: review asks when someone looks, and never at an interval. No review is sent. |
| Daemon → Forgejo, later | Its adapter, with a token | Pull requests, once |
| Forgejo → daemon, later | Webhooks, on a listener the home network reaches | What changed in a pull request |
| Daemon → the git of a forge | `git fetch`, into review's own clones | The commits of a pull request, once for each head |
| Feature → feature, in one daemon | The [event bus](events.md) | What happened: a change that moved, later which session works on which branch |
| Machine ↔ machine, code | The forge | Branches |
