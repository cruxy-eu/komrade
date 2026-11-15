We are pivoting from a Git worktree/tmux management CLI tool, to full agentic software factories.

This means we need to rip out some old stuff (original .kommrade.toml, copy rules, layouts etc).

## Goals

- Ability to run multiple factories (different projects).
- Ability to spread work across machines (herdr.dev style).
- Run agent sessions on any number of machines (laptop, desktop, rented server).
- Keep tickets and workflows in boards that place work on machines and advance from what agents report.

## Technologies

- `iroh` and `irpc` for communication between machines.

## Daemon

`komrade daemon` runs a daemon, 
running on your own user like tmux,
ideally via `systemd --user` with lingering enabled.
Each daemon has its own secret key and node ID,
and its allowlist decides who may connect.
If two users are wanted,
then separate daemons should be run.
Running as `root` is never allowed.

## Factory

- A factory has its own Kanban board with its own tickets (issues)
- A factory refers to multiple repositories.


## Machine

Each machine runs its own komrade server (daemon) and sessions.

Mchines connect peer-to-peer over `iroh`. 
A relay server helps them find each other and carries traffic when a direct connection
is not possible. 
Traffic stays end-to-end encrypted. 
By default, we will use `iroh.local.cruxy.eu`,
overridable by `relay_url` in the daemon config.

To add a machine:
- Install `komrade` on the node
- Run `komrade machine pair` on the node to start the pairing process.
- This prints a ticket that can be used from another host

```
$ komrade machine add <name> <ticket>
```

### Example

I have a laptop and a devbox VM.
I run two daemons on the devbox, `dev1` and `dev2`,
so I will run this on my laptop:
- `komrade machine add devbox-dev1 <ticket-from-dev1>
- `komrade machine add devbox-dev2 <ticket-from-dev2>

Machines can be listed and removed:

```
$ komrade machine list
# komrade machine rm|remove <name>
```

## Kibernetika

A light-weight control plane that looks similar to Kubernetes/kube-rs.
- Resources with metadata, spec, and status
- Metadata with finalizers, annotations, deletion_timestamp

## Session

A session just resembles a tmux session.

```
$ komrade session ls|list
$ komrade session rm|remove
$ komrade session start 
$ komrade session start -m devbox -n project # Start new session on machine `devbox` for factory (namespace) project in `~`
$ komrade session attach <name> # Attaches terminal to tmux session
```

## Agents

Agents are Markdown files and have a set of skills, hooks, ...:

```md
---
name: dimitri
role: Developer
skills:
  - commit
  - linear
hooks: []
description: "A senior software engineer"
---
You are a senior software engineer.
```

## Seats

The concept of a seat resembles a desk or a workshop in a company.
Different agents can work on these seats, 
which means different agents can work on the same stuff/context.


## Stable addresses

The combination of agents and seats gives a stable address that can be used.

```
dimitri@workshop
```

This is what can be used for agents to talk to eachother.
So a session 

## Legacy stuff

The code is a mess, and still refers to some old stuff.
These things can be ripped out when encountered:
- Layouts: tmux KDL layouts are no longer supported
- Project `.komrade.toml` configs
- More to be added when found


## Architecture

```
| Kibernetika 

```

## Hard parts

There will be different things with the same name in different layers:

`Session` definition in Kibernetika, and the actual `Session` (TmuxSession).
`Worktree` definition in Kibernetika, and the actual `Worktree` (Gitoxide).
`Worktree` definition in Kibernetika, and the actual `Session` (TmuxSession).
