# Target architecture

This document describes where komrade is heading: an agentic software factory.
Agents run on many machines, `komrade attach` reaches any session from anywhere, and boards of tickets drive agents through workflow phases.
It is a target, not a description of today; see [Status](#status) for what is already built.

## Status

Done:

- **Workspace restructure** (#66): libraries under `crates/`, `komrade-core` → `komrade-machine`, `komrade-usecase` → `komrade-factory`, issue and phase types moved out of the kernel into their domains, one `komrade` binary with `komrade daemon`.
- **`komrade-daemon`** (#67): the daemon's composition root and serving extracted into its own crate; the console can be embedded with `embed-console`; `komrade-dev` runs the same daemon over seeded parts.
- **[tmux sessions](#tmux-sessions)** (#68): every session is a tmux session on the default server, named after its worktree, so it shows up in `C-b s`; `open` and `sessionize` are one operation; dtach is no longer used; session commands live under `komrade session`.
- **Issue lifecycle**: issues move between phases, are enabled or disabled (the desired state, stored and persisted), and are deleted through the API; the console's move, play/pause and delete are real.

- **`komrade start`**: creates an enabled issue in the workflow's entry phase through the local daemon (`POST /api/issues/start`), failing clearly when no daemon runs.
- **Local-only daemon**: the CLI reaches the daemon over a Unix socket (0600); the HTTP port binds to `127.0.0.1` by default.
- **Session owners and windows**: a session can have an `owner` (starting again with it returns the same session) and runs commands in named windows that keep their output and exit status; dtach, the `parent` field and `komrade session tree` are gone.

- **Orchestrator**: `komrade-orchestrator` runs in the daemon and reconciles every issue with its session (owner `issue/<n>`, one worktree and tmux session per issue, one window per phase), on a 2s sweep and on nudges after board commands; see [Reconciling one issue](#reconciling-one-issue).
- **Agents and harnesses**: `StartAgent` names an agent defined in `~/.config/komrade/agents/<id>.md` or the repo's `.komrade/agents/`; its harness (Claude Code today) turns it into a command; a phase whose agent is not defined waits.
- **`komrade-dirs`**: komrade's config, data and runtime directories are resolved once, by the binaries.

- **Machines pair**: every daemon has a key (`komrade-net`), `komrade machine pair|add|list|rm` let one daemon reach another, and a machine that is reached can be asked whether it is there; see [Trust and pairing](#trust-and-pairing).

Next: the rest of the fleet, sessions on other machines over iroh (steps 5 and 6 of the build order); multiple factories and `-n` are built on top of it afterwards.
In parallel, exploring [seats](#seats-exploring).
The full sequence is in [Build order](#build-order).

## Goals

- Run agent sessions on any number of machines (laptop, desktop, rented server).
- See and switch to every session from your own tmux (`C-b s`), as if it were local.
- Keep tickets and workflows in boards that place work on machines and advance from what agents report.
- Keep agents running when the network, a laptop, or a board goes away.

## Two layers, one daemon

The system is split along *who owns the truth*.

| Layer | Owns | Truth lives | Runs on |
|---|---|---|---|
| **Machine** | sessions (tmux sessions), worktrees | locally on each machine | every daemon |
| **Factory** | tickets, workflows, phases, scheduling | one sqlite per factory | any daemon that enables it |

Sessions are facts about a machine: only that machine knows whether its tmux session is alive.
So every machine is the source of truth for its own sessions, and nothing is replicated.

Tickets are shared state with a single writer.
So every factory lives in exactly one place.

The factory sits on top of the machine layer and is a *client* of it, just like the CLI.
The machine layer never depends on ticket types.
A factory refers to a session as `(MachineId, SessionId)`.

Both layers ship in the same binary and run in the same process.
They are separated by crate boundaries, which keeps the option to run factories in their own process later.
`komrade daemon` runs the daemon; `komrade-dev` runs the same daemon with seeded data for development.

## Vocabulary

- **daemon** — the process, `komrade daemon`; one per machine, managed by launchd or systemd and auto-started by the CLI.
- **machine** — a host in the mesh, and the daemon's always-on session role; managed with `komrade machine pair|add|list|rm`.
- **factory** — the ticket and workflow role for one project; a daemon can host several.
- **mesh** — the machines that reach each other. Reaching goes one way: the machine that adds another reaches it.

A box that only hosts boards is a daemon whose machine role has `capacity = 0`.

## CLI

`komrade start` means "start this work", and what happens next is up to the factory's workflow.
Running a session by hand, without an issue, is a separate, lower-level command.

| Command | Layer | Does |
|---|---|---|
| `komrade start "fix the login bug"` | factory | creates an issue and enables it; the orchestrator starts whatever the workflow's phase needs |
| `komrade session start "…"` | machine | today's `start`: a worktree plus a session right now, with no issue |

Session-level commands live under `komrade session` (`start`, `ls`, `open`, `rm`, `prune`); the top level is for work.

### Choosing the factory: `-n`

Every factory-level command takes `-n <factory>` (like `kubectl -n <namespace>`).
Without it, the factory is resolved in order:

1. `-n <factory>`;
2. the `KOMRADE_FACTORY` environment variable;
3. `factory = "…"` in the repo's `.komrade.toml`, so inside a repo you never type it;
4. `default_factory` in the user config.

`-n` takes a factory name or a `FactoryId` prefix.

### Where a started issue lands

`komrade start` creates the issue, enabled, in the workflow's entry phase: the first phase with an action (today `Coding`, which starts the agent).
A workflow can name an explicit entry phase to override that.
`--on <machine>` sets the issue's machine override.

`komrade start` goes through the local daemon, where the orchestrator runs; if no daemon is running it fails and says to start one with `komrade daemon`.

## Overview

```
            ┌──────────── console (WASM) / CLI ─────────────┐
            │  iroh komrade/api/1 (HTTP for external)       │ iroh
            ▼                                               │
 ┌──────────────── komrade daemon on "home" ──────────────┐ │
 │  FACTORY "komrade"     FACTORY "website"                │ │
 │   issues · workflows · reconciler (sqlite per factory)  │ │
 │        │ machine client (in-process or over iroh)       │ │
 │  MACHINE role: sessions (tmux) · worktrees              │ │
 └────────┬──────────────────────────┬────────────────────┘ │
          │ iroh (QUIC, holepunch,   │                      │
          │ relay fallback)          │                      │
 ┌────────▼─── daemon "herdr" ───┐ ┌─▼──── daemon "laptop" ─▼───┐
 │ MACHINE role                  │ │ MACHINE role               │
 │  agent sessions (tmux)        │ │  local tmux session runs   │
 │  worktrees ← fetch/push ──┐   │ │  `komrade attach #42` ────►│ PTY bytes
 └───────────────────────────┼───┘ └────────────────────────────┘ from owner
                             ▼
                    git forge (origin)
```

## Transport: iroh

All daemon-to-daemon, CLI-to-daemon and console-to-daemon traffic runs over [iroh](https://iroh.computer).

- Every daemon has an ed25519 keypair; its public key is its `MachineId`, so there are no addresses to manage.
- iroh uses QUIC with holepunching and falls back to relays, so machines behind NAT connect without port forwards or a VPN.
- QUIC streams are independent: one stream per RPC call, event subscription or PTY attach, so a busy terminal never stalls control traffic.
- Protocols are separated by ALPN: `komrade/machine/1` and `komrade/api/1`.
- Traffic is end-to-end encrypted; relays only see ciphertext.
- The relay is the `iroh-relay` that `[daemon] relay_url` names; machines that pair use the same one.
- A daemon without `relay_url` is local: it has no key, joins no mesh, connects to no machine and none connects to it.

There is no SSH in the architecture.
iroh already provides identity, encryption and reachability, and a second trust system would have to be kept in sync.

iroh is pinned and wrapped in `komrade-net`, so API churn stays contained.

### RPC: irpc

Protocols are defined with [irpc](https://github.com/n0-computer/irpc): one enum per protocol, one variant per request, each with its response channel type.

- Oneshot for commands, such as starting or stopping a session.
- Server streaming for listings and event subscriptions.
- Bidirectional streaming for PTY attach.

An irpc client is either in-process (tokio channels, no serialization) or remote (over iroh) behind the same API.
So a factory reaches its own machine and remote machines in the same way.

irpc lives only in adapter crates; see [Transport abstraction](#transport-abstraction).

If PTY throughput over irpc streams proves insufficient, attach moves to a raw iroh stream on its own ALPN.

### Trust and pairing

iroh provides identity, not authorization.
Each daemon keeps an allowlist in `~/.config/komrade/machines.toml` and rejects unknown keys at connection time.

Every key in the allowlist has a role, and roles gate ALPNs:

| Role | `komrade/machine/1` | `komrade/api/1` |
|---|---|---|
| `machine` | yes | yes |
| `client` (browser) | no | yes |

A leaked browser key can do only what the UI API allows.

Pairing uses tickets:

1. `komrade machine pair` on the new machine prints a short-lived, single-use ticket containing its `MachineId`, relay URL and a pairing secret.
2. `komrade machine add <name> <ticket>` on a machine already in the mesh connects and proves the secret.
   The new machine then lets the adding machine in, and knows it under its host name (`inbound` in its `machines.toml`).
   The adding machine knows the new machine under `<name>` as one it reaches (`outbound`), and does not let it in.

Trust goes one way, as with ssh: adding a devbox on a laptop lets the laptop reach the devbox, not the devbox the laptop.
For both ways, each machine adds the other.
What the devbox has to tell the laptop goes over the connection the laptop opened.

What machines say to each other, and how it is written as bytes, is `komrade-protocol`; `komrade-net` only moves those bytes over iroh, so speaking another protocol is replacing that crate.
A daemon without `relay_url` stays local and refuses what concerns machines.
A daemon starts when its relay does not answer, and exits with an error when `relay_url` is set and is not a URL.
When it cannot join the mesh for another reason (its key cannot be read, the endpoint cannot bind) it runs without it and refuses what concerns machines.

`komrade machine pair --client` does the same for a browser, which stores its keypair in IndexedDB.

`komrade machine add --ssh <host>` may later be added as sugar for `ssh <host> komrade machine pair | komrade machine add <name> -`.
Installing and starting the daemon on a machine is the user's job.

The CLI never goes over the network to its own daemon: it talks to it over a Unix socket (`$XDG_RUNTIME_DIR/komrade/daemon.sock`, falling back to komrade's data dir), created with mode 0600 so only the owning user can connect.
File permissions are the authentication; there is no port and no key to manage.
iroh is only for traffic between machines and from the console.

The daemon's HTTP port (console, and the HTTP API for local tools) binds to `127.0.0.1` by default.
The HTTP API has no authentication, so exposing it on other interfaces takes an explicit `--listen`.
It therefore leaves out what decides who may connect to this machine: `/api/machines` and `/api/pair` are served on the Unix socket only.

## Transport abstraction

Logic never knows how it is reached or how it reaches others.
Every protocol follows the same four-level stack as today's `komrade-api-*` crates:

```
application (komrade-machine, komrade-factory,   ports as RPITIT traits, no irpc/iroh/HTTP
             komrade-orchestrator)
        ▲ implements port            ▲ called by
  *-client adapter              *-server adapter        irpc/HTTP, maps spec ⇄ domain types
        └──────────── *-spec ────────────┘              serde types + irpc protocol enum
                        ▲
                  komrade-net                            iroh endpoint, ALPN router, allowlist, pairing
```

- **Application crates own their ports.**
  The orchestrator depends on a `Machines` port (start a session, subscribe to its log from a cursor, send input), defined in `komrade-orchestrator` in the usecase style: RPITIT, `Has*` capability traits, no `async_trait`.
  The machine layer's operations are plain methods on its `Client`.
- **Spec crates** hold serde types and the irpc protocol enum; irpc itself is transport-agnostic.
  `komrade-api-spec` must still build for WASM with irpc included; verify this early.
- **Server adapters** map protocol requests onto application calls: `komrade-machine-server` over `komrade-machine`, `komrade-api-server` over the `ServerOps` port.
- **Client adapters** implement ports over a protocol: `komrade-machine-client` implements the orchestrator's `Machines` port.
  `komrade-api-client` exposes one typed API with HTTP and iroh backends behind features.
- **`komrade-net`** is the only crate that knows iroh: endpoint, ALPN routing, the allowlist and roles, pairing tickets.
- **`komrade-daemon`** assembles the daemon (see [Daemon crate](#daemon-crate)).
- **Binaries** are the only place that builds concrete parts (stores, clients, backends) and hands them to the daemon.

Tests use mock ports (`test_support`) for logic, and in-process irpc for adapter roundtrips; no test needs a network.

The rule is enforced in CI with `cargo-deny` bans:

```toml
[bans]
deny = [
  { name = "iroh", wrappers = ["komrade-net"] },
  { name = "irpc", wrappers = ["komrade-machine-spec", "komrade-machine-server", "komrade-machine-client", "komrade-api-spec", "komrade-api-server", "komrade-api-client", "komrade-net"] },
]
```

## Daemon crate

`komrade-daemon` is a library that holds everything a daemon embeds:

- the machine role (a `komrade-machine` `Client`);
- the factories it hosts, each a board plus an orchestrator running its reconcile loop;
- the servers: `komrade-machine-server` and `komrade-api-server` (HTTP and iroh), mounted on `komrade-net`;
- the adapters binding `ServerOps` to the board and machine layers, and the domain ⇄ wire mapping;
- the console bundle, embedded in the binary at build time (behind a feature, with a directory override for development), so `komrade daemon` serves the console on its own.

It follows the composition style: concrete facades that bind the ports' associated types, no type parameters on composition structs.
It does not build its parts; binaries build the stores, clients and backends and inject them:

- `komrade daemon` injects the real machine client and on-disk stores;
- `komrade-dev` injects seeded sessions and in-memory stores.

So both binaries run the same daemon; only the parts differ.

## Wire specs

There are two wire specs, and they never share types.

| Spec crate | Audience | Transports | Encoding | Stability |
|---|---|---|---|---|
| `komrade-machine-spec` | daemon ↔ daemon, factory ↔ machine | irpc over iroh, or in-process | postcard | internal; versioned by ALPN, machines upgrade together |
| `komrade-api-spec` | CLI, console, external systems | HTTP over a Unix socket (CLI), irpc over iroh (`komrade/api/1`, console), HTTP + SSE (external) | JSON, postcard | public; evolves compatibly |

Each adapter maps its spec onto machine and factory types.
Internal protocol changes never leak into the public API, and the other way round.

`komrade-api-spec` stays core-agnostic and WASM-compatible.
It must also stay postcard-compatible: no `#[serde(tag)]`, `#[serde(flatten)]` or `#[serde(untagged)]`.
A postcard roundtrip test guards this.

`komrade-machine-spec` is native-only.

## Machine layer

The machine layer is `komrade-machine`'s `Client`, served by the daemon.

### tmux sessions

A komrade session *is* a tmux session in the machine's default tmux server, not a process behind a separate holder like dtach.

- Starting a session (`sessions.start` from the orchestrator, or `komrade session start` by hand) creates the worktree and a detached tmux session named after the worktree (the `sessionize` naming), rooted in it, running the agent or shell.
- A tmux session komrade starts says which directory it belongs to, in its `@komrade_worktree` option.
  The shell of a worktree is the session that says so, or else one that says nothing and was started in that directory; its name is only what it is listed as, since every repository has a `main`.
- The session keeps running in the background while you are elsewhere, detached, or disconnected; killing that tmux session (or the tmux server) ends it.
- Because it is an ordinary tmux session, it shows up in your normal session tooling: `C-b s` (`session-switcher.sh`, which lists `tmux list-windows -a`) lists it next to your own sessions, with a live `capture-pane` preview.
- The screen lives in tmux, so the machine can read it without attaching: previews, and working / blocked / idle detection for [agent reporting](#how-agents-report-back).

`open` and `sessionize` merge into one operation:

- inside tmux: `switch-client -t <name>`;
- outside tmux: `tmux attach -t <name>`;
- if the tmux session is gone: recreate it in the worktree, then switch.

The window-attaches-to-PTY path (`attach_pty`, `find_or_create_for_session`, `respawn_pty`) is removed for local sessions.

In code, the `PtyBackend` handle is identified by a tmux session name instead of a socket path, `TmuxPtyBackend` targets the default server by name (`new-session -d -s`, `has-session`, `kill-session`), `DefaultContext` uses it, and dtach is gone (the `komrade-dtach` crate was removed).

### Machine protocol

- **Commands:** `sessions.start`, `sessions.stop`, `sessions.rm`, `sessions.send` (write input to the PTY), `sessions.report` (the agent-side entry point) and `machine.info` (capacity, free slots, available repos, hosted factories).
- **Listings:** `sessions.list`.
- **Events:** a per-session event log with a monotonic `seq`, subscribable from a cursor; it holds state changes (started, working, blocked, idle, exited) and agent reports.
- **Streams:** PTY attach, carrying input and resize one way and output bytes the other.

`sessions.start` carries an `owner` (e.g. `issue/42`: which factory and issue manage the session), opaque to the machine.
It doubles as the idempotency key: starting again with the same owner returns the existing session.

A session runs each command it is given in its own named window (for the orchestrator, one per phase: `coding`, `testing`).
Windows stay after their command ends, keeping the output and the exit status, which the owner reads to decide what happens next.

### Admission control

Several factories can target the same machine.
The machine enforces its own capacity and rejects starts beyond it; a factory keeps the ticket waiting and retries.

### Attach from anywhere

`komrade attach <query>` searches sessions across every machine in the mesh, using today's matching (id prefix, directory, branch, prompt words).

- A local session is a tmux session; attaching switches to it.
- A remote session opens an attach stream over iroh, which attaches to the tmux session on the owning machine, and puts the local terminal in raw mode.

To keep `C-b s` complete, komrade mirrors each remote session as a *local* tmux session whose window runs `komrade attach <id>`.
Remote agents then appear next to local ones; inside a mirror you are one tmux level deep, as with `ssh` + `tmux attach` today.

The console opens the same attach stream over iroh and renders it with xterm.js.

## Factory layer

A factory is one project: a board of tickets, a workflow, a set of repos, and its own sqlite file under `~/.local/share/komrade/factories/<id>.db`.
A daemon hosts any number of factories.
A factory is identified by a `FactoryId` (a ULID) and has a display name; every factory-scoped API request carries the `FactoryId`.

### Board and orchestrator

A factory has two parts, in two crates:

| Part | Crate | Does | Depends on machines |
|---|---|---|---|
| **Board** | `komrade-factory` | the record of work: issue commands (create, move, enable/disable, delete), workflows, queries | no |
| **Orchestrator** | `komrade-orchestrator` | drives machines: the reconcile loop | yes, through the `Machines` port |

- The dependency points one way: the orchestrator depends on the board, never the reverse.
- A board works without any machines, so issues can be moved by hand and board logic is tested without mocking machines.
- The `Machines` port is defined in `komrade-orchestrator`, the only crate that needs it.
- The orchestrator changes issues only through the board's commands, so every change goes through the same rules and emits the same events as a change made from the console.

### Where tickets live

Tickets live in komrade-owned sqlite, one database per factory, behind the `IssueRepository` port.

- External trackers (Linear, GitHub Issues) can be added later as import or sync adapters, never as the source of truth.
  Tickets carry fast-changing run state that does not belong in an external tracker.
- Tickets are not stored as files in git.
  Run state changes too often, and a factory can span several repos.

### Orchestration: reconcile loop

The orchestrator is a controller in the Kubernetes sense: it compares desired state with actual state and acts to close the gap.

| | Lives in | Example |
|---|---|---|
| **Desired state** | the issue, in the factory's sqlite | #42 is enabled in `coding`, on `herdr` |
| **Actual state** | sessions on machines and their event logs | #42's session on `herdr` is running, or exited 0 |

There is no separate schedule or outbox: the issue row *is* the durable intent.

Two words, never mixed up:

- **enabled** — the desired state, stored on the issue (`Issue::enabled`): the orchestrator may work on it in its phase. Moving into an auto-play phase enables it; the console's play/pause buttons enable and disable it.
- **running** — the status, derived by the orchestrator from the issue's session: whether the phase's action is actually running right now.

#### Reconciling one issue

Each pass looks at one issue and does at most one step; running it again is always safe.

Today, on one machine, the steps are decided from the issue and the windows of its session:

- a phase's window runs while the issue has left that phase or is disabled: kill it;
- a phase's window exited: rename it to `<phase>-<n>` to keep its output; if it is the enabled issue's current phase, a command advances the issue on exit 0 and disables it otherwise, and an agent disables it (the user decides what's next);
- the issue is enabled, its phase has an action and no window runs it: run it in a window named after the phase, after marking the issue with the `komrade.io/session` finalizer.

Deleting works as in Kubernetes.
Every resource carries an `ObjectMeta` (`kibernetika-apimachinery`): a `deletion_timestamp` and a list of finalizers, each naming who must clean up before the resource may go.

- Deleting an issue sets its `deletion_timestamp` and disables it; with no finalizers it is removed at once.
- Asking to remove the worktree adds the `komrade.io/worktree` finalizer (only when a session exists to clean up).
- The orchestrator stops the deleted issue's phase windows, removes the worktree and branch if asked (keeping them, with a warning, when they hold uncommitted or unpushed work), then orphans the session: it clears the owner, so the session lives on as a plain session.
  It removes each finalizer once its cleanup is done, and removing the last one removes the issue.
- Sessions owned by an issue that no longer exists are orphaned too, never removed.
- Nothing is blocked while an issue is deleted; the console shows it as "Deleting…" without actions.

The target, across machines:

- **Should run, no session:** pick the machine (placement) and call `sessions.start`.
- **Session running:** nothing to do, or apply the phase's policy (for example, flag it when blocked for too long).
- **Session finished or reported done:** advance the issue through the board's commands, which may make it want to run again in the next phase.
- **Machine unreachable or full:** mark the issue as waiting for its machine; a later pass retries.

The orchestrator changes issues only through the board's commands, so its changes obey the same rules and emit the same events as changes from the console.

#### When it runs

- after a board command changes an issue (an in-process nudge);
- when an event arrives on a session log it follows;
- on a periodic sweep over all enabled issues.

Passes are level-triggered: they read current state, not the event that caused them.
So a missed nudge, a lost event, a crash or a restart is fixed by the next pass.
The `UseCaseEvent` bus stays best-effort and UI-only; nudges only make reconciliation faster, never correct.

#### Placement

Placement answers "which machine runs this issue's phase".
The first and only implementation is explicit: the issue's machine override, otherwise the factory's `default_machine`.
Automatic placement (labels, load, cost) can be added later behind the same call.

`komrade start --on <machine> …` sets the issue's machine override; `komrade session start --on <machine> …` starts a bare session directly on a machine, without a factory.

#### Idempotency and recovery

- `sessions.start` carries the key `(factory, issue, phase, attempt)`, so a pass that retries a start never creates a second session.
- The orchestrator follows each session's event log from a stored cursor.
  If a factory is down, machines keep running agents and keep logging; on restart, the orchestrator lists its sessions, resumes each log from its cursor, and the sweep reconciles every enabled issue.

Machines own session truth; factories own issue truth.

### Seats (exploring)

This section is an exploration, not a decision.
Today every issue owns its work: owner `issue/<n>`, one worktree and one tmux session, and each phase's agent or command runs in a window there.
Agents have no identity beyond their definition; one runs per phase, then it is gone.

[OpenRig](https://github.com/mvschwarz/openrig) models it the other way round.
Its long-lived unit is the *seat*: a stable address like `impl@product-team` with an agent definition, a harness and a model, whose conversation can be replaced while the seat stays.
Work is sent to seats (`rig send impl@product-team "…"`) and queued by them; seats share the rig's checkout, and agents create per-task worktrees themselves.

The idea for komrade is to keep both units, each for what it is good at:

- **The issue owns the code**: its worktree and branch, so phases hand over without copying and the forge carries the branch between machines.
- **The seat owns the agent**: an address `<seat>@<factory>` (e.g. `coder@komrade`), an agent definition, and a place on a machine.
  An issue in an agent phase is assigned a seat, and the seat's agent works in the issue's worktree.

What seats could give:

- **Addressing**: review feedback, follow-up prompts and other agents reach an agent by address (`sessions.send`), not by session id.
- **Capacity**: a machine hosts a fixed number of seats, so admission control counts seats, and issues wait for a free seat instead of failing a start.
- **Continuity**: a seat keeps its context across issues (skills, memory, `CLAUDE.md`), or resets it per issue, as its policy says.
- **Visibility**: the board shows who works on what, and `C-b s` could list seats rather than issues.

Open questions:

- Is a seat a tmux session (with one window per assigned issue) or a slot that issue sessions are placed into?
- Does a seat serve one issue at a time, or queue several?
- Are seats declared per factory (like a rig spec), per machine, or both?
- How do seats relate to phases: does a phase name a seat, an agent, or a role that seats fill?
- What happens to a seat's conversation when it moves to another issue: kept, summarized, or reset?

## How agents report back

Agents report about their *session*; the factory turns that into ticket changes.
The machine layer never learns what a ticket is, and an agent can only affect the ticket its session belongs to.

### Signal sources

1. **Observed by the machine**, for any agent:
   - process lifecycle and exit code;
   - activity read from the tmux pane (`capture-pane`): working, blocked on input, idle;
   - commits and pushes on the session's branch.
2. **Agent hooks.**
   When starting a session, komrade writes hook configuration into the worktree (for Claude Code: `SessionStart`, `Stop`, `Notification`).
   Each hook runs `komrade session event <kind>`, giving exact "turn finished" and "needs permission" signals.
3. **Explicit reports**, through an MCP server (`komrade mcp`, a stdio child process added to the agent's MCP config) or the equivalent `komrade report` CLI:
   - `report_progress(message)`, `report_done(summary)`, `report_blocked(reason)`;
   - `comment(text)`;
   - `propose_ticket(title, description)` for follow-ups and sub-tickets.

### Path

```
agent ──stdio──► komrade mcp ──unix socket──► local daemon (machine role)
   appends SessionReport { seq, kind, payload } to the session's event log
        ──irpc/iroh (event subscription)──► factory that started the session
   factory usecase maps the report onto the ticket
        ──UseCaseEvent──► console
```

### Guarantees

- **Attribution.**
  An agent only receives `KOMRADE_SESSION_ID`.
  The daemon knows the session's `owner`, so an agent never names a ticket or factory and cannot claim another.
- **Durability.**
  Reports are written to the machine's session log first.
  Delivery is at-least-once; factories deduplicate by `(machine, session, seq)`.
- **Silent agents.**
  Each phase defines what observed signals mean: for example, exit code 0 without `report_done` moves to review, blocked for longer than a threshold is flagged on the board, a non-zero exit retries or fails.
  Agents that never report still move through the board; explicit reports make it more accurate.

### Factory to agent

Ticket context goes into the session at start, as the prompt and a `TICKET.md` in the worktree.
While a session runs, the factory can write into it with `sessions.send`, for review feedback or follow-up prompts.

## Console

The console is a Dioxus/WASM app of static assets.
It can be served by a daemon, from a CDN, or opened locally, and connects to whichever factories it is paired with.

It talks `komrade-api-spec` over iroh on `komrade/api/1`.
`komrade-api-client` gets an iroh backend next to its HTTP backend, behind the same typed API.
On the server, the `ServerOps` port is unchanged; the iroh handler and the HTTP router are two adapters over it.

Browsers cannot holepunch, so iroh in WASM is relay-only.
Board traffic is unaffected; terminal traffic sees relay latency.
Running an `iroh-relay` next to the factory keeps the setup self-sufficient.

HTTP + SSE stays for external systems (webhooks, CI, scripts) and for local development with `komrade-dev`.

### Switching factories

The console is paired once, with one daemon: its *gateway*.
It can switch between every factory in the mesh.

- `factories.list` on `komrade/api/1` returns a `FactorySummary { id, name, machine }` for every factory in the mesh.
  The gateway builds it from its own factories plus `machine.info` of every machine it trusts, which lists the factories each hosts.
- Factory-scoped requests go to the gateway.
  If the factory is hosted elsewhere, the gateway forwards the request over `komrade/api/1` to the hosting daemon, using its `machine` key.
- The browser key only has to be trusted by the gateway, so there is no mesh-wide allowlist sync.

The console keeps the selected `FactoryId` in its route (`/f/<id>/board`), so links to a board or ticket are stable.
Connecting directly to the hosting daemon, skipping the gateway hop, is an optimization for later.

## Code between machines

Each machine keeps its own clones and creates the ticket's worktree locally, using the existing worktree logic.
A phase ends by pushing the ticket branch to the forge; the next phase, possibly on another machine, fetches it.
The git forge is the only channel for code.

## Communication summary

| From → To | Channel | Carries |
|---|---|---|
| Console → factory | api-spec over iroh (`komrade/api/1`, via relay) | tickets, board events, browser terminal |
| External systems → factory | api-spec over HTTP + SSE | integrations, scripts, webhooks |
| CLI → own daemon | Unix socket (0600) | local operations, proxy to the mesh |
| CLI or daemon → other machines | machine-spec over iroh | list and attach sessions |
| Factory → machines | machine-spec, in-process or over iroh | start and stop sessions, event subscriptions, input |
| Agent → factory | MCP, hooks or CLI → local session log → factory subscription | progress, done, blocked, comments, proposed tickets |
| Machine ↔ machine (code) | git forge | ticket branches |

## Workspace layout

Libraries live under `crates/`; the three deliverables stay at the top level.

```
Cargo.toml              members = ["komrade", "komrade-dev", "komrade-console", "crates/*"]
komrade/                bin `komrade`: the CLI, and `komrade daemon` which builds real parts and runs komrade-daemon
komrade-dev/            bin `komrade-dev`: builds seeded parts and runs komrade-daemon
komrade-console/        the Dioxus/WASM console app
crates/
  # shared
  komrade-kernel/       cross-layer identifiers only: SessionId, MachineId, FactoryId
  komrade-counter/      generic named counters
  komrade-logging/
  komrade-dirs/         komrade's config, data and runtime directories
  kibernetika-apimachinery/        Kubernetes-like resources: ObjectMeta, finalizers, the Resource trait
  kibernetika-controller-runtime/  Kubernetes-like controllers: the reconcile loop, nudges
  komrade-net/          iroh endpoint, ALPN routing, allowlist, roles, pairing
  komrade-protocol/     what machines say to each other, as bytes
  komrade-daemon/       the daemon: roles, servers, adapters, embedded console
  # machine layer
  komrade-machine/      application layer: runs sessions, worktrees, config (was komrade-core)
  komrade-session/      session domain: Session, matching, the SessionStore port and registry
  komrade-git/  komrade-pty/  komrade-agent/  komrade-check-git/
  komrade-tmux/  komrade-tmux-layout/
  komrade-machine-spec/  komrade-machine-server/  komrade-machine-client/
  # factory layer
  komrade-issue/        issue domain: Issue, IssueNumber, IssueTitle
  komrade-workflow/     workflow domain: Workflow, Phase, PhaseId, PhaseAction
  komrade-factory/      board application layer: issue commands and queries (was komrade-usecase)
  komrade-orchestrator/ the reconcile loop and placement; owns the Machines port
  komrade-store-sqlite/ factory persistence, one database per factory
  # UI and external API
  komrade-api-spec/  komrade-api-server/  komrade-api-client/
```

Naming rules:

- Crates are named after their domain or layer, never after a code role like `core`, `usecase` or `kernel` alone.
- Domain types live with their domain: `IssueNumber` in `komrade-issue`, `PhaseId` in `komrade-workflow`.
  `komrade-kernel` keeps only identifiers that both layers and the specs must share.
- The persisted unit of work is an `Issue`; a *ticket* is the board's view of an issue (a card with derived run state) and lives in the console.

## Build order

1. Restructure: move libraries under `crates/`, rename (`core` → `machine`, `usecase` → `factory`), move issue and phase types out of the kernel, merge `komrade-cli` and the server binary into `komrade/`; no behavior change. (Done.)
2. Extract `komrade-daemon` from the `komrade` library (adapters, `CoreServer`, serving) and embed the console bundle; `komrade` and `komrade-dev` only build parts. (Done.)
3. tmux sessions instead of dtach: name-based PTY handle, `TmuxPtyBackend` on the default server, `DefaultContext` switched over, `open` and `sessionize` merged, `komrade-dtach` dropped from `komrade-machine`; session commands move under `komrade session`. (Done.)
4. Local factory loop, all on one machine: `komrade start` creates an enabled issue through the local daemon's Unix socket, `komrade-orchestrator` in the daemon with an in-process `Machines` port, the reconcile loop, entry phase. (Done; multiple factories come after the mesh, in step 7.)
5. `komrade-net` (done), `komrade-machine-spec`, `-server` and `-client`, served by `komrade-daemon`; the orchestrator's `Machines` port and remote machines over iroh; add the `cargo-deny` bans.
6. Mesh: allowlist and `komrade machine pair|add|list|rm` (done), `--on`, the orchestrator's `Machines` port over iroh for remote `sessions.start`, `komrade attach` across machines, remote sessions mirrored as local tmux sessions.
7. Multiple factories: sqlite per factory, `-n` resolution.
8. Agent reporting: session event log with cursors, `komrade mcp`, hook injection, phase policies for silent agents.
9. Console over iroh: api-spec on `komrade/api/1`, iroh backend in `komrade-api-client`, browser pairing, `factories.list` with gateway forwarding, browser terminal.
10. Optional: Linear and GitHub sync adapters.
