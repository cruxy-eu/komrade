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

A session can have an `owner`, an opaque key.
Starting again with the same owner returns the same session.
A session runs commands in named windows that keep their output and their exit status.

In code, `komrade-pty` declares the backend and the handle of a session's process, and `komrade-tmux` implements them over the default tmux server.
`komrade-machine` starts, opens, lists and removes sessions over them, and names a new session's branch and worktree from its prompt.
It never names tmux itself.

## Worktrees, projects and the overview

A machine's worktrees are found in its [projects](../domains/fleet.md#project): `[projects.<name>]` in `config.toml`, with `paths` and `aliases`.
`komrade-machine` searches them, and keeps what it found in a cache, so nobody who reads waits for the search.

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

The fleet is for my own machines, most of them in one house, and it has to keep working when the internet does not.

Today a daemon finds the others through the relay that `relay_url` names, and through nothing else.
A relay on the internet is then a single thing outside the house that the whole fleet leans on.

*Target.*
Three things take that away:

| What | Does |
|---|---|
| **The relay runs at home.** | `relay_url` names an `iroh-relay` on the home network. Machines at home reach it without the internet. A machine on the road reaches it when it is reachable from outside, and that is the only part that needs the internet. |
| **Machines on one network find each other.** | iroh can announce and find machines on the local network by itself. With it, two machines in the house connect with no relay at all. |
| **A daemon remembers where it reached a machine.** | The last address that worked is tried first the next time. |

Pairing needs the two machines to reach each other once, through the relay or on the same network.
Trust is the allowlist in `machines.toml`, and has never needed the internet.

Whether to do this, and where the relay lives, is a decision about the fleet: see [open questions](../open-questions.md#the-mesh-without-the-internet).
Nothing of the first two milestones of [the plan](../plan.md#milestones) waits for it, because they run on one machine.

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
They are the fleet's own work, and [the plan](../plan.md) lists them only where it waits for them: [step 18](../plan.md#18-the-fleet-in-the-inbox) waits for the first two.

1. **A machine reports.**
   `komrade-protocol` gains the report of a machine: its projects, its worktrees with their branch and their [repository](../domains/fleet.md#repository), and its sessions with whether each is alive.
   For komrade HQ it also carries [what git knows](../domains/changes.md#what-git-knows) of each change, and a daemon answers a request for the diff of one of its worktrees.
   Two daemons also bring each other's [review store](../domains/reviewing.md#reviews-in-a-fleet) up to date.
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
| Daemon → daemon | The mesh, `komrade-protocol` | Pairing and reachability today; reports, starts, attach, the diff of a worktree and the records of the review store later |
| Daemon → GitHub | `komrade-github`, with my login | Pull requests, for the overview and for review. No review is sent. |
| Daemon → Forgejo, later | Its adapter, with a token | Pull requests |
| Daemon → its own worktrees | git | What each checkout holds: review's first source |
| Feature → feature, in one daemon | The [event bus](events.md) | What happened: checkouts that changed, a change that moved |
| Machine ↔ machine, code | The forge | Branches |
