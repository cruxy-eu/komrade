# Build plan

The plan builds the [target](architecture/README.md) in steps.
A step is one pull request, or a few: each compiles, passes CI, and leaves `main` working.
A step names what it delivers and what it depends on, so steps that do not depend on each other are built side by side.

The steps are grouped into six phases and one track.
The phases build the new model, in the order that makes each one usable on one machine before the mesh carries it.
The review track holds what is left of the first plan, which built the inbox and the diff, and it waits for none of the phases.

## Phases

| Phase | komrade can | Steps | Released as |
|---|---|---|---|
| **A. The model** | Hold factories, their projects, workspaces and sessions on one machine. Show them as one tree in HQ, the picker and the CLI. Show every session of a workspace as a terminal in HQ. | A0 to A7, with A1b and A4b, [P1 to P7](#projects-in-factories), and [H1 to H9](#the-main-screen) | `v0.2.0` |
| **B. Status and the Walkie Talkie** | Say what each agent is doing, from its hooks. Carry mail between sessions and me, and let me answer what waits for me from one list. | B1 to B5 | `v0.3.0` |
| **C. The journal** | Keep what happened, with who did it, and show it live. | C1 to C4 | `v0.4.0` |
| **D. Orchestration** | Hold missions, tasks and dispatches, supervise workers, and show a factory's board. Later, take tasks from Linear or GitHub. | D1 to D7 | `v0.5.0` |
| **E. Komrades** | Keep personas that wake on mail, on a schedule and on events, and let one work a board. | E1 to E4 | `v0.6.0` |
| **F. The fleet** | Pair machines into one fleet, place work on any of them, hand mail across, and attach from anywhere. | F1 to F7 | `v0.7.0` |
| **The review track** | Show what is new since my last look, fetch ahead, undo, show the overview of a pull request and the diff of a branch with no pull request, take my reviews, merge, speak to a Forgejo. | 18 to 23, 26, 28 | With the release that is next when a step lands. |

The design is for the fleet from the first step: an address names no machine, and every factory has a hub, which in phases A to E is the one machine there is.
Phase F moves hubs and work to other machines, and redoes nothing.

## Releases

komrade is released under a version, and every phase has one.

- **A phase is a minor version.**
  Phase A has `v0.2.0`, and so on to `v0.7.0` for the fleet.
  `v0.1.0` is komrade as it was when phase A began, released by [step A0](#a0-releases).
  `v0.2.0` and `v0.3.0` were not released, and `v0.4.0` holds the phases A to C.
- **A step that is usable by itself may be released between two phases**, as a patch version: `v0.2.1`.
- **A step of the review track is released with whatever comes next.**
- **`v1.0.0` is the whole target**: the six phases, and the review track up to reviews.
- **A release is a tag on `main`.**
  The version of the Cargo workspace says which, and the notes of a release are generated from what changed since the one before.

## Order

```mermaid
flowchart LR
  subgraph A["A · The model"]
    A0["A0 releases"]
    A1["A1 checks"] --> A1b["A1b crate names"]
    A1b --> A2["A2 names"]
    A2 --> A3["A3 fleet of one"]
    A3 --> A4["A4 workspaces,<br/>the core"]
    A1b --> A4b["A4b sessions,<br/>the core"]
    A4 --> A5["A5 feature<br/>and host"]
    A4b --> A5
    A5 --> A6["A6 clients"]
    A5 --> A7["A7 terminal<br/>in HQ"]
    A6 --> H1["H1 the list"]
    H1 --> H2["H2 palette<br/>and keys"]
    H1 --> H3["H3 files<br/>at the side"]
    H1 --> H4["H4 the dialog"]
    H4 --> P1["P1 a project is<br/>called a project"]
    P1 --> P2["P2 factories<br/>with projects"]
    P1 --> P3["P3 directory of<br/>a workspace"]
    P3 --> P4["P4 a repository<br/>joins"]
    P2 --> P5["P5 dialog selects<br/>a project"]
    P3 --> P5
    P2 --> P6["P6 switch of<br/>factories"]
    P3 --> P7["P7 a directory<br/>that stays"]
    P4 --> H5["H5 smart input"]
    P5 --> H5
    P6 --> H5
    H3 --> A7
    A7 --> H6["H6 panes"]
    H3 --> H7["H7 every file"]
    P2 --> H8["H8 the old projects<br/>leave"]
    P6 --> H9["H9 top of<br/>the window"]
  end
  subgraph B["B · Status and the Walkie Talkie"]
    B1["B1 hooks<br/>and status"] --> B3["B3 delivery"]
    B2["B2 mail"] --> B3
    B2 --> B4["B4 in HQ"]
    B3 --> B5["B5 Questions and<br/>Briefing"]
    B4 --> B5
  end
  subgraph C["C · The journal"]
    C1["C1 first slice"] --> C2["C2 who asks"]
    C1 --> C3["C3 kept"]
    C1 --> C4["C4 in HQ"]
  end
  subgraph D["D · Orchestration"]
    D1["D1 core"] --> D2["D2 feature"]
    D2 --> D3["D3 supervision"]
    D2 --> D4["D4 board in HQ"]
    D2 --> D5["D5 review closes<br/>the loop"]
    D5 --> D6["D6 old factory<br/>leaves"]
    D2 --> D7["D7 tasks from<br/>a tracker"]
  end
  subgraph E["E · Komrades"]
    E1["E1 a persona"] --> E2["E2 triggers"]
    E2 --> E3["E3 who works<br/>the board"]
    E1 --> E4["E4 in HQ"]
  end
  subgraph F["F · The fleet"]
    F1["F1 one trust list"] --> F2["F2 control plane<br/>over the mesh"]
    F2 --> F3["F3 machines report<br/>and reconcile"]
    F3 --> F4["F4 hubs elsewhere"]
    F4 --> F5["F5 mail across"]
    F3 --> F6["F6 attach from<br/>anywhere"]
    F2 --> F7["F7 one journal"]
  end
  A5 --> B1
  A5 --> B2
  A5 --> C1
  A7 --> B3
  H4 --> B1
  A7 --> B1
  B3 --> D1
  B1 --> D3
  C2 --> E2
  D2 --> E3
  B2 --> E1
  A6 --> F1
  B3 --> F5
  C3 --> F7
  R18["18 new since<br/>my last look"] --> R23["23 reviews"]
  R23 --> D5
```

Phases B and C start side by side once A5 is in.
B3 waits for A7 too, which brings typing a line into a terminal.
D5 waits for steps 18 and 23 of the review track, so those two are built before phase D ends, and `v0.5.0` holds them.
Phase F waits for the clients of A6 alone, so it can start early, and its later steps take in what B and C built.

## What is built

| Built | By |
|---|---|
| Sessions in tmux, the daemon as a service, the overview, the picker, the menu bar item, pairing two machines. | Before these specs. |
| The control plane with subject streams, review as a state machine, pull requests from GitHub, review's clones, the files of a change from git, HQ with the inbox and the diff, the archive with what the forges last said. | Steps 1 to 3 and 6 to 16 of the first plan. |
| Review knows changes and no rows, and `komrade_review_inbox` maps changes and checkouts to items, so a pull request with no worktree here is an item too. | Step 29 of the first plan. |
| Read and unread: the read mark, the local head and the pushed head of a change, the count of new commits, `mark-read` and `mark-unread`, the inbox followed for the head that counts, and in HQ the dots, `Unread` and `All`, and "Unread counts". | Step 17 of the first plan. |
| Fetching ahead: while someone follows the inbox, the pushed heads of the unread changes that changed last, as many as `review.fetch_ahead` says, and every unread local head. An unread change then opens at once, also without the internet. | Step 19 of the first plan. |
| A branch with no pull request: the files of a change at its local head, read in review's own clone against the base that its checkout states, for whoever follows it with that head, and fetched again by a refresh. A stamp keeps which head it was written at. In HQ, the diff of such a branch, the moment that the files of a checkout are as of, and that a branch with no base has nothing to be compared with. | Step 22 of the first plan. |
| The order of the list: `changed_at` on each item, the list ordered by last activity, and Display options with "Changed in", "Unread counts" and "Show". | Step 30 of the first plan. |
| In HQ: the command palette behind `⌘K` and every key behind `?`, made from the commands that the shell and each feature state, with Display options and the worktrees that nobody adopted in it, `⌘[`, `⌘]`, `\` and `G` `I`. | H2. |
| In HQ: the files at the right side of the window, under folders that nest and collapse, which `⌥F` hides, and Changes in the whole main area, with a head for each repository of a workspace. | H3. |
| In HQ: every file in one scroll, `⌥A`, sideways scroll and zoom. Code selected with the mouse and copied with `⌘C`. `⌘R`. | Step 3 of the first plan, and later pull requests. |
| In HQ: every file of the worktrees of a workspace at the side, next to the ones that changed, and `⌘P`, which finds one by its name. | H7. |
| Worktrees and repositories in projects of the fleet alone: `[projects]` of a config is not read any more, which the daemon says in its log. | [Step H8](#projects-leaves). |
| `komrade_sessions_api`, `komrade_sessions_server` and `komrade_sessions_client` with one operation, now `open-terminal`, which `komrade_daemon` carries out with `komrade_machine`. They grow into the feature `sessions` in phase A. In HQ, `T` opens the session of a workspace. | Ahead of steps 24 and 25 of the first plan, which phase A replaces. |
| A lobby with the picker when I remove the session I am in, and `komrade stop`. | After the first plan, outside it. |
| The checks `sans-io`, `dependencies`, `crate-names`, `workspace-rules` and `ci-parity`. | Step 2 of the first plan. |
| The list of HQ: a card for each workspace under the heading of its factory and folder, with its pull requests and its sessions, headings that are selected and collapsed, `Workspaces` and `Inbox`, and every workspace from the start. | [Step H1](#h1-the-list). |

## Phase A: the model

### A0. Releases

Delivers:

- A release workflow, after the one of `tomverelst/jot`: a tag `v<version>` on `main` starts it.
  A gate checks that the tag is the version of the Cargo workspace, that the commit is on `main`, and that CI passed on it.
  Then `cargo-deny` runs again, `komrade` is built for each target on a runner of its own, with `komrade_hq` and `komrade-menubar` for macOS, [the checks of komrade HQ](guidelines/checks.md#the-macos-job) run on macOS, the archives get their checksums and a build provenance, and a GitHub Release is made with notes generated from what changed.
  A manual run is a dry run: it checks the gate without stopping, runs `cargo-deny`, builds and checks komrade HQ, and publishes nothing.
- `just version` and `just release-gate`, which the workflow runs, and the workflow declared in `xtask` as one that is no check.
- `v0.1.0`: komrade as it is today, as the first release.

`komrade_hq` joined the release in [step A6](#a6-the-clients), and the menu bar item, `komrade-menubar`, after it.

Depends on: nothing.

### A1. The checks

Delivers:

- `cargo xtask sans-io` reads every crate of the workspace, with the hyphenated crates that are sans-IO as a list: `komrade-kernel` and `kibernetika-apimachinery`.
  [Step A1b](#a1b-crate-names) replaced the list with the rows of the two crates, as `komrade_kernel` and `kibernetika_apimachinery`.
- The [checks to come](guidelines/checks.md#checks-to-come): `test-support`, the error checks, `exhaustive-errors` and `dyn-errors`. Each gets a job of its own in CI, from the list that `cargo xtask --list` prints.
- [The error guideline](guidelines/errors.md) holds for new crates. The crates that use `exn` are a list that only shrinks.
- `komrade-console` and `komrade-tmux-layout` are removed, with `--console`, the `embed-console` feature, the two error variants of layouts and `examples/layout-*`.

Depends on: nothing.

### A1b. Crate names

Delivers:

- Every hyphenated crate that the target keeps is renamed with underscores, with its directory: `komrade_kernel`, `komrade_session`, `komrade_machine`, `komrade_git`, `komrade_github`, `komrade_pty`, `komrade_tmux`, `komrade_dirs`, `komrade_logging`, `kibernetika_apimachinery`, `kibernetika_controller_runtime`, and the packages `komrade_dev` and `komrade_menubar`.
  One string then names a crate in `Cargo.toml`, in its directory and in code, so one search finds all three.
- The binaries keep the names they are installed under.
- Each renamed crate gets a row in [the crate layout](architecture/crates.md#the-groups), so the `dependencies` and `sans-io` checks hold it, and every row names it by its new name.
- `crate-names` lets `kibernetika_` pass as a second prefix.
- `komrade_session` and `komrade_machine` are renamed and nothing else: their redesign is [step A4b](#a4b-sessions-the-core).
- The crates that leave are not renamed: they stay on the list of `crate-names` until their step removes them, and nothing else is on it.

It is a rename alone, in one pull request, and changes no behaviour.

For `komrade_session` and `komrade_machine`, the rows that this step writes describe the two crates as they are: both do IO, with what each depends on today.
[Step A4b](#a4b-sessions-the-core) replaces those rows with the ones of the redesign, so the checks pass after either step.

Depends on: A1.

### A2. Names

Delivers:

- In `komrade_kernel`: `FactoryName`, `WorkspaceName`, `SessionName`, `KomradeName` and the [`Address`](domains/workspaces.md#address), each a value object with its own error.
- The stores become the archive: `komrade_workspace` and `komrade_workspace_sqlite` are renamed to `komrade_archive` and `komrade_archive_sqlite`, with `ArchiveContext`, `SqliteArchive` and `archive.db`. A daemon moves its database file once.

Depends on: A1b.

### A3. The fleet of one

Delivers:

- `komrade_fleet`, `komrade_fleet_api`, `komrade_fleet_server`, `komrade_fleet_client`, `komrade_fleet_conformance`: the [fleet directory](domains/fleet.md#the-fleet-directory) with this machine in it, and the feature `fleet` on the control plane.
  The directory, and every factory in it, is kept in SQLite: in the archive, `archive.db`, and in no TOML file.
- [Factories](domains/workspaces.md#factory) declared in the directory: `komrade factory add`, `set`, `list`, `rm`.
  A factory has [a directory](domains/workspaces.md#its-directory) on this machine: one that is there, or one that komrade makes.
  Its repositories are read from the clones below it, and there may be none yet.
- No project becomes a factory by itself: I declare each factory, and a daemon's first start makes a directory with this machine and no factory.

Built so: the directory holds this machine by its name, kept in the document of the directory, with the directory of each factory on it, and each factory its name, its aliases, the repositories I named, the [codes](domains/workspaces.md#a-code-for-a-repository) I gave and its hub, which is this machine.
Declaring a factory makes its directory, keeps the change, and only then answers: a change that cannot be kept is refused, and nothing changed.
A directory is kept as the path that every symbolic link in it leads to, so two factories never share one under two names.
The repositories of the clones in the directory of a project are live state, which nothing keeps: the workspaces [find them](domains/workspaces.md#how-a-worktree-is-found), and the daemon hands all of them on each time.
A clone that is gone takes its repository with it, unless the directory of the project is wholly empty then: that is how it looks while its disk is away.
A directory that cannot be searched, and a clone that git cannot read for once, lose none.
A clone hidden as `.bare` is gone when nothing is there any more, not even an empty directory, although the `.git` file next to it still names it.
The workspaces search the projects whose hub is this machine alone, so the clones of the others wait for [F4](#f4-hubs-elsewhere).
The picker and `komrade session` read `[projects]` until steps A4 to A6 replaced them, and the rows of review did until [it left](#projects-leaves).
A machine's key, labels and capacity wait for [F1](#f1-one-trust-list) and [F3](#f3-machines-report-and-reconcile), and who works a board for [E3](#e3-who-works-the-board).
The daemon hands on each clone with its path and the repository of its `origin` (`FoundClone`), which A4 takes to learn the clones a machine has.

Depends on: A2.

### A4. Workspaces, the core

Delivers:

- `komrade_workspaces`: factory and workspace as resources on `kibernetika_apimachinery`, the side of the hub and the side of the machine, with its contracts `Checkouts` and `WorkspaceStore`, and its events.
  It names no session: the daemon starts the first one, once the workspace is made.
- `komrade_workspaces_git`, which fills `Checkouts`.
  The git parts of `komrade_machine` do not move to it.
  Steps [A5](#a5-the-feature-and-the-host), [A6](#a6-the-clients) and [D6](#d6-the-old-factory-leaves) replace or delete them, so moving them first would be wasted work, and `Checkouts` does not behave as they do, while `komrade session` stays as it is until A6.
- `komrade_workspaces_conformance` for `WorkspaceStore`, which `komrade_archive_sqlite` passes.
- A workspace holds one worktree for each repository it touches, from the start, and a worktree may carry a [stack](domains/workspaces.md#a-stack-in-a-workspace).
- [Adopting](domains/workspaces.md#made-by-komrade-or-adopted): a machine states the worktrees it finds below the directory of a factory as discovered.
  None is adopted by itself: I adopt one, under a name I may choose, and the sessions in its directory become sessions of it, so nothing I have today is made again.
- The [folders](domains/workspaces.md#folders) of a factory, made from its directory, such as `platform/0.19`.
  In `komrade_kernel`, `FolderName`, and an [`Address`](architecture/addresses.md) that holds the folders of its workspace; in `komrade_session`, the name of a terminal with them.

Built so far: adopting, archiving, removing and starting a workspace in the core, with the git adapter and the store.
A workspace is started in clones that the machine has, and takes the [default set](domains/workspaces.md#the-default-set) of its factory when none is named, or every repository of it when it has no such set.
I set it with `komrade factory add` and `set`.
A repository that the machine lacks is [cloned](domains/workspaces.md#cloning-one) first, while other requests go on, from the URL it was named by, which the fleet directory keeps now.
The `origin` of a clone on another machine is not known here until machines report theirs, in [F3](#f3-machines-report-and-reconcile).
Its first session is my shell: an agent, a model and a brief come with [B1](#b1-hooks-and-status).
What a daemon was making or removing when it ended is [finished](domains/workspaces.md#what-was-cut-off) by the next one, when the loop of [A5](#a5-the-feature-and-the-host) asks for it.
A worktree that I deleted by hand does not come back.

Depends on: A3.
How a machine finds its clones is [settled](open-questions.md#finding-the-clones-a-machine-has).

### A4b. Sessions, the core

Delivers:

- `komrade_session`, redesigned as the sans-IO core of the feature [`sessions`](domains/sessions.md): the sessions of one machine as a state machine, each with its name, its [place](domains/sessions.md#its-place), a workspace, the home of a Komrade or none, and its directory, the agent in it and its status.
  What opening a session means, matching a loose query to a session and the names it hands out move into it from `komrade_machine`.
  Its outputs ask for a terminal to be started, attached to, typed into or ended, and its events say what happened.
  It declares its contracts `SessionStore`, `Terminals` and `Seat`, with their errors, and all three in memory behind its feature `memory`.
- `komrade_session_files`: `SessionStore` over files, one for each session, in the data directory.
  It is today's registry, moved out of the core, and it reads today's registry files as they are, so no session of mine is lost.
- `komrade_session_conformance`, which the store in memory and `komrade_session_files` pass, and for the `Seat` the one in memory and the one of `komrade_tmux`.
- `komrade_machine` as the terminal runtime behind `Terminals`, over `komrade_pty` and `komrade_tmux`, with no decision left in it, and `komrade_tmux` as the `Seat`, where I look at a terminal.
  Its git parts stay next to that until [A5](#a5-the-feature-and-the-host), [A6](#a6-the-clients) and [D6](#d6-the-old-factory-leaves) replace or delete them.
- The CLI and `komrade_daemon` carry on over the new core: `komrade session` and `open-terminal` behave as before.

Every session that this step knows is a free one, in the worktree it was started for: no workspace and no Komrade exists yet.
The place of a session and its name in its place come with [A5](#a5-the-feature-and-the-host), where a session is first started in a workspace, and the agent in it and its status with [B1](#b1-hooks-and-status), which brings `komrade_agents` and the hooks that report it.
Attaching to a terminal as a stream of bytes and typing a line into one come with [A7](#a7-the-terminal-in-hq).

Depends on: A1b.

### A5. The feature and the host

Delivers:

- `komrade_workspaces_api`, `komrade_workspaces_server`, `komrade_workspaces_client`: the feature `workspaces`, with the tree of every factory as live state.
- `komrade workspace adopt <path> [--name <name>]`, over that feature.
- The feature [`sessions`](domains/sessions.md) grows on `komrade_sessions_api`, `komrade_sessions_server` and `komrade_sessions_client`, which exist and serve `open-terminal`, over the core of [step A4b](#a4b-sessions-the-core): the place of a session and its name in its place, starting, ending and renaming a session in a workspace or in a plain directory, a free session, and the sessions of the machine as live state.
- `komrade-daemon` is renamed `komrade_daemon`, as the other crates that stay were, and grows: it mounts fleet, workspaces, sessions and review, runs the reconcile loop of this machine on `kibernetika_controller_runtime`, and routes their events.
  It carries the old factory until [step D6](#d6-the-old-factory-leaves).
- Review's rows are the workspaces, and the sessions are listed under them, each stated by its feature through the routing. The inbox groups by factory.
  They take the place of the rows that `CheckoutReporter` read from the cache of worktrees of `komrade_machine`.
- `komrade_machine` starts a session in a directory it is handed, next to making a worktree for one as today: the worktrees of a workspace come from `komrade_workspaces_git`.
- `komrade-dev` seeds factories, workspaces and sessions.

Built so far:

- `komrade_daemon` has its name.
- The feature `sessions` has its live state, and starts, renames and ends a session, each with its place and its name, in a directory that `komrade_machine` is handed.
- The host tells the feature `sessions` which directory is which workspace, and a session whose worktree is adopted keeps that place.
- A workspace is started [with its first session](architecture/control-plane.md#starting-a-workspace-with-its-session).
- Archiving and removing a workspace [ends its sessions](domains/workspaces.md#the-life-of-a-workspace) before its worktrees go.
  While an agent works in one, the daemon refuses until the consent names that session.
- `komrade session rm`, `komrade stop`, and `d` on a session in the picker, end only the session when its worktree is adopted: the workspace and its worktree stay.
  For `komrade stop` that is so until [step A6](#a6-the-clients).
- The feature `workspaces`, its three crates, and the daemon that mounts it over the archive and `komrade_workspaces_git`.
  The fleet tells it of every factory, and it [searches](domains/workspaces.md#how-a-worktree-is-found) their directories.
- `komrade workspace adopt`.
- `komrade-dev` seeds workspaces, and worktrees that nobody adopted.

- `komrade factory rm` refuses while the factory has [a workspace left](domains/workspaces.md#removing-a-project).

Depends on: A4 and A4b.

### A6. The clients

Delivers:

- HQ's sidebar with factories, folders and workspaces as tiles, which is built.
  What HQ becomes from there is [the main screen](#the-main-screen), in steps of its own.
- The discovered worktrees in HQ's sidebar and in the picker, with Adopt in HQ.
  Adopting from the picker is no part of this step any more: the picker stays as it is, and `komrade workspace adopt` does it in a terminal.
  The worktrees outside every factory's directory, listed apart, until [`[projects]` left](#projects-leaves).
- The CLI of [workspaces and sessions](cli.md#workspaces): `komrade workspace`, `komrade session`, `komrade start`, `komrade attach`.
- Starting a workspace gets a command of its own, `komrade workspace start`, with `komrade start` for short.
  `komrade session start <words>` makes a worktree for its session for now, also below the directory of a factory, where it is listed as discovered.
- The commands that archive and remove a workspace: `komrade workspace archive` and `rm`, which the refusal of `komrade factory rm` names.
- `komrade stop` removes the [workspace](domains/workspaces.md#the-life-of-a-workspace) of the session I am in, over `remove-workspace`, and my terminal lands in the lobby.
  In an adopted clone it ends only the session, and in a worktree that I did not adopt it does what it did before.
  `remove-workspace` takes who asks, and `komrade stop` ends with its tmux session, before the worktrees go.
  So the lobby says which workspace did not go whole, and why, from `unfinished` of the live state.
- The picker's `d` and `D` over the control plane: they still delete a worktree that nobody adopted, and a whole clone once I typed its name.
- `komrade_picker`, over the clients of the control plane, with everything the picker does today but merging a pull request, which [step 26](#26-merging-through-a-forge) brings back.
- `pair`, `add`, `list` and `remove` of machines as operations of the feature `fleet`, and `komrade machine` over them.
  They call the pairing that is there, `komrade-net`, which stays as it is, one-way trust included, until [step F1](#f1-one-trust-list).
- `komrade hq`, which opens the app, and `komrade_hq` in the release: a binary of its own, next to `komrade` in the archives for macOS.
- The menu bar item reads health through the control plane.
- The overview leaves.
  With it go the git parts of `komrade_machine` that only it and the picker used: the cache of worktrees, removing a worktree or a clone that has no session, and bringing a branch up to its remote after a merge.
  Its `BuildDirs` leaves too: the workspaces [measure and clean the build directories](domains/workspaces.md#build-directories).
  Since [`[projects]` left](#projects-leaves), no client lists a worktree outside every project.
  `komrade-api-spec` and `komrade-api-server` keep `GET /api/health` and the issues and the workflow of the old factory, until [step D6](#d6-the-old-factory-leaves).
  `komrade start` starts a workspace from here on, and an issue is started over `POST /api/issues/start`.
  `komrade_machine` and `komrade_session` stay.

Built so far, in the feature `workspaces`:

- [Removing a worktree](domains/workspaces.md#removing-a-worktree) that nobody adopted, and a whole clone, with the sessions there that the request names.
- `komrade factory rm` is not held back by [an adopted clone](domains/workspaces.md#removing-a-project).
- [A record that cannot be read](domains/workspaces.md#a-record-that-cannot-be-read) holds up no other workspace, and can be dropped.
- The [build directories](domains/workspaces.md#build-directories): how much each takes, while a client looks, and cleaning them.
- [The worktrees in no factory](domains/workspaces.md#what-is-in-no-project), with their project, so that the picker shows and removes the same as before while I declared no factory.
  They left again with [`[projects]`](#projects-leaves).

Built so far, in the feature `sessions`, which the CLI and the picker use:

- `open-terminal` in place of `open-session`: it shows a session, or a tmux session that I started by hand, in the tmux client that is named or the one I used last.
- `start-terminal`, `read-terminal` and `prune-sessions`.
- `end-session` takes who asks, when they are in a tmux session: when that is the one that ends, its clients go to the lobby.
- The live state says the branch, the prompt and the start of a session, and lists every tmux session that komrade did not start.
- [The worktree of a session](architecture/control-plane.md#the-worktree-of-a-session): `start-session-in-worktree` makes one, and `end-session-with-worktree` removes it, over the `Checkouts` of the workspaces and never when it is a workspace.
  Both leave in [step D6](#d6-the-old-factory-leaves).

Built so far, in the feature `fleet`:

- [`pair-machine`, `add-machine`, `list-machines` and `remove-machine`](architecture/control-plane.md#the-machines-of-the-fleet), and how the machine stands on the mesh as live state.
  `komrade machine` goes through them, and `/api/machines` and `/api/pair` are gone.
- [The health of the daemon](architecture/control-plane.md#the-health-of-the-daemon) as a subject, with `change-polling`, which the menu bar item reads.
  `/api/polling` is gone, and `GET /api/health` stays for whoever watches the daemon from outside.
- The file `repo-codes` has the [codes that the factories give their repositories](domains/workspaces.md#a-code-for-a-repository).

Built so far, of the picker, in place of `komrade-session-picker`:

- [`komrade_picker`](domains/sessions.md#the-picker) follows the live states of `fleet`, `workspaces`, `sessions` and `review`, and everything it does is an operation.
  Its keys, its order and its search are as they were, and so is all it lists while I declared no factory.
- `d` and `D` over `end-session-with-worktree`, `remove-worktree` and `remove-clone`.
- `m` says that merging is not there, until [step 26](#26-merging-through-a-forge).
- The overview is gone, with its routes, the cache of pull requests over `gh`, and what only it and the picker used in `komrade_machine`.

Built so far, of the old HTTP API:

- `/api/sessions` and `/api/events` are gone, from the socket and from the TCP listener, and so is the crate `komrade-api-client`.
  What is left is the health, the issues and the workflow.

Built so far, of the CLI of workspaces and sessions:

- [`komrade workspace start`](cli.md#workspaces), and `komrade start` for short, over `propose-workspace` and `start-workspace-with-session`.
  It starts the best of what was proposed, and nothing when that is no new workspace.
  Its first session is a terminal: `--agent` and `--model` come with [step B1](#b1-hooks-and-status), and `--label` with labels on machines.
- `komrade start` made an issue of the old factory, with a `--description`, and no command does that any more.
- `komrade workspace show` and `open`.
- [`rename-workspace`](architecture/control-plane.md#the-operations-of-workspaces), which changes the title of a workspace alone, with `komrade workspace rename` over it.
  `komrade workspace list` shows a title that is not the name; HQ and the picker show the name.
- [`komrade session end`, `rename` and `read`](cli.md#sessions), `komrade attach`, which reaches this machine alone until [step F6](#f6-attach-from-anywhere), and `komrade pick`.
  `komrade session open`, `rm` and `pick` stay as they were.
- `komrade workspace list --factory`, `komrade session list <workspace>`, and `komrade session start <workspace> --name <n>`, which makes no worktree.
  `komrade workspace list --needs-me` came with [step B1](#b1-hooks-and-status).
- [`komrade hq`](cli.md#the-daemon-and-its-clients), and `komrade_hq` in the archives of a release for macOS.
  It is a plain binary, with no signature or notarisation by Apple.
  It has [one window](domains/hq.md#one-window) for each daemon, which a second start brings to the front.

Built so far, of the inbox:

- Every row of a worktree comes from the tree of the workspaces, and none from the overview.
- [What wakes the rows](domains/changes.md#what-wakes-the-rows): while someone follows the inbox, the machine watches the branches of its clones.
- A row whose branch was merged [names the merged pull request](domains/changes.md#what-the-workspaces-state), which the picker shows, finds and marks it by.
- For the picker alone, such a row names a pull request that was closed, or an open one that does not concern me, too.
- [`check-pull-requests`](architecture/control-plane.md#the-operations-of-review) asks the forges again before the picker removes what was merged.

Depends on: A5.

#### The archive before phase B

Two pieces of work follow A6, in this order, and both come before [B1](#b1-hooks-and-status).

1. `archive.db` gets [a schema version](domains/reviewing.md#the-version-of-the-archive), and a daemon makes a backup of it before it migrates it.
   This is built.
2. The sessions are kept in the archive, in SQLite, instead of in a file for each.
   What the files hold is [taken over once](domains/sessions.md#where-the-records-are), and the files stay.
   This is built.

**Only what a release wrote is kept readable.**
What a build of `main` wrote in between may change its form, with no reader of the old one and no migration.
What [`v0.1.0`](#a0-releases) wrote is its database of review, which is `archive.db` now, and an archive with no version.

### The main screen

The [main screen of HQ](domains/hq.md), as [`hq-main-screen.html`](hq-main-screen.html) shows it, comes in steps that are each useful by themselves.
What each needs from the daemon that is not there yet is named, and a step whose daemon part is missing draws nothing in its place.

| Step | HQ can | Waits for |
|---|---|---|
| [H1](#h1-the-list) | Show headings and cards, collapse and select them. | Nothing. |
| [H2](#h2-the-palette-and-the-keys) | Do everything from `⌘K`, and name every key behind `?`. | H1 |
| [H3](#h3-the-files-at-the-side) | Show the changed files at the right side, and the code at its full width. | H1 |
| [H4](#h4-the-dialog) | Start a workspace from a name or a branch, in a folder. | H1 |
| [P1 to P7](#projects-in-factories) | Show projects in their factories, start a workspace in a project, switch between factories, and say which directory stays. | H4 |
| [H5](#h5-the-smart-input) | Start one from a number, a link or words of a title. | P1 to P6 |
| [A7](#a7-the-terminal-in-hq) | Show sessions as tabs, with Changes on demand. | H1, H3 |
| [H6](#h6-panes) | Drag tabs into panes, and keep the layout. | A7 |
| [H7](#h7-every-file-at-the-side) | List every file of a workspace. | H3 |
| [H8](#projects-leaves) | Know the projects of the fleet alone: `[projects]` leaves. | P2, and my projects |
| [H9](#h9-the-top-of-the-window) | Give each part of the window its own head, with no bar across it. | P6 |
| [B1](#b1-hooks-and-status) | Start an agent with a brief, show every status, and keep in `Inbox` what waits for me. | H4, A7 |

H1 to H5 need no terminal in HQ.
The panes wait for H6, and agents wait for B1.

#### H1. The list

Built.

It delivers:

- [Headings](domains/hq.md#headings), one for each factory and folder, in one order that stays, and [cards](domains/hq.md#cards).
- A heading that is selected and collapsed, with the mouse and with the keys: `J`, `K`, the arrows, `⏎` and space.
- [`Workspaces` and `Inbox`](domains/hq.md#the-inbox-is-a-filter) in place of `All` and `Unread`. `Inbox` keeps what is unread and what has a failed check, until B1 adds the sessions that wait for me.
- Every workspace is in the list: "Changed in" starts on "Any time".
- `N` and `P` for the next and the previous file go, with their hints.

Not in this step:

- The "+" of a heading, and `N` and `⌘N`, which came with [H4](#h4-the-dialog), whose dialog they open.
- Reading only [once Changes is in sight](domains/hq.md#changes).
  A selected card still shows its change at the right, so selecting it reads the change, as today.

The title and the start of a session come from the live state of the [sessions](architecture/control-plane.md#sessions), which the app joins to the cards.

Needs of the daemon, and is drawn without until it is there:

- The last activity of a session: until then its age is the time since it started.

Depends on: A6, whose rows it draws.

#### H2. The palette and the keys

Delivers:

- The [command palette](domains/hq.md#command-palette), over one table of commands that also makes `?`, with "Open in my terminal" and Display options in it.
- The worktrees that nobody adopted open in it, in place of the menu at their line.
- `⌘[`, `⌘]`, `\`, `G` `I` and the rest of [the keys](domains/hq.md#the-keys) that are about what is there.
- The line of hints goes, and so do the buttons of refresh and Display options.

Needs of the daemon: nothing.
Depends on: H1.

#### H3. The files at the side

Delivers:

- The [files that changed](domains/hq.md#the-files-at-the-side), at the right side of the window, which `⌥F` hides and shows.
- [Changes](domains/hq.md#changes) in the whole main area, with a head for each repository, and no strip.
- Opening a workspace marks its change read only while Changes is in sight.

Needs of the daemon: nothing.
Depends on: H1.

#### H4. The dialog

Built.

It delivers:

- `komrade_hq_start`: [the dialog](domains/hq.md#starting-a-workspace-and-a-session), with factory, folder, repositories, base branch, and a name or a branch to start from, a plain shell, a command in it or no session, and what it will make.
- The first session starts, and since [A7](#a7-the-terminal-in-hq) it opens in HQ.
- The "+" of every heading and the one above the list, `N` and `⌘N`, all of them new with this step.
- A factory with no workspace has its heading: the daemon states the group of every factory, also while it has no row.
- "Runs on" is drawn once there is a second machine, with [F3](#f3-machines-report-and-reconcile).

In the daemon, `start-workspace` takes a branch that I name myself or one that exists, `propose-workspace` says what my words would make, and `list-branches` says what a workspace can start from.
Of [`start-workspace-with-session`](architecture/control-plane.md#starting-a-workspace-with-its-session), which does both steps of the dialog and of `komrade workspace start`, the daemon serves it, and both send it.

`start-session` takes the command that the shell runs first.

Depends on: H1.

#### Projects in factories

These steps correct what is built.
On 2026-12-11 these specs merged the project into the factory, and Tom settled on 2026-12-27 that [a factory has projects](open-questions.md#by-tom-on-2026-12-27).
What the code called a factory is a [project](domains/workspaces.md#project): it has the directory, the repositories, the codes, the default set and the workspaces.
What a [factory](domains/workspaces.md#factory) is, a name over several projects with its hub and its Komrades, is not there yet.

They come before H5, and each is one pull request that leaves `main` working.
The steps above, from A2 to H4, were built before, and say "factory" where the code said so.

#### P1. A project is called a project

Built.

It is a rename alone, and changes no behaviour.

It delivers:

- `FactoryName` becomes `ProjectName` in `komrade_kernel`, and so on through `komrade_fleet`, `komrade_workspaces`, their `_api`, `_server`, `_client` and `_conformance`, `komrade_daemon`, `komrade_archive_sqlite`, `komrade_hq_inbox`, `komrade_hq_start`, `komrade_hq`, the picker, `komrade` and `komrade-dev`: about 130 files.
  `komrade-factory` and the other crates of the old agent factory are something else, and keep their names until [step D6](#d6-the-old-factory-leaves).
- `komrade factory` becomes `komrade project`, with no `komrade factory` until P2.
- On the wire: `declare-project`, `change-project`, `remove-project`, `projects` in the tree and in the directory, `project-changed`, `project-removed`.
  The daemon and its clients are installed together, so nothing reads the old names.
- The group of a project in the inbox is `project:<name>`.
  That was what the group of an entry of `[projects]` was called, so that one got another name first, `configured-project:<name>`, until [`[projects]` left](#projects-leaves).
  The types of those entries in `komrade_machine` and `komrade_daemon`, which were called `Project` too, were renamed with it: `ConfiguredProject`.
  So was the key of a worktree in `outside`, `configured_project`.
- `[daemon] workspaces_root` starts on `projects` in the data directory instead of `factories`.
- In `archive.db`, the fleet directory holds `projects`, and the column of a workspace's project is `project`.

Depends on: H4.

#### P2. A factory has projects

Built.

It delivers:

- `FactoryName` in `komrade_kernel` again, now for what has projects, and `Factory` in `komrade_fleet`: its name, its aliases and its hub.
  Each project names its factory, and the hub goes from the project to the factory.
- `declare-factory`, `change-factory` and `remove-factory`, and the factory of each project in the live state of `fleet`.
- [`komrade factory add`, `list`, `show`, `set`, `rm`](cli.md#factories), and `--factory` on `komrade project add` and `set`.
  Without `--factory`, `add` takes the only factory there is, and otherwise asks for one by name.
- `komrade factory rm` refuses while a project is left.
- HQ, the picker and the CLI list projects under their factories where they list projects by themselves, as `komrade project list` does.
  Those are that list and the list of projects in the dialog of a new workspace; the picker has no such list.
  The headings and the addresses stay.

Depends on: P1.

#### P3. The directory of a workspace

Built.

It delivers:

- A new workspace in a project of several repositories [always has its outer directory](domains/workspaces.md#its-layout-on-disk), also with one repository in it.
  Before, it had one only when it took several.
- Which of the two a workspace has is decided when it is made, and kept with it: `layout`, a field that every record has.
  An adopted worktree is the directory itself.
  No release kept a workspace, so a record without that field is not read, and is listed as one that cannot be.
- In the inbox, a workspace with that directory has a row under it for its repository, also when it has one.
  Its [card](domains/hq.md#cards) looks as before: with one repository and no pull request it shows the branch.
- Nothing on a disk is moved.

Depends on: P1.

#### P4. A repository joins a workspace

Built.

It delivers:

- [`add-repository`](domains/workspaces.md#adding-a-repository) in `komrade_workspaces` and on the control plane: a worktree next to the others, on the branch of the workspace, with the clone made first when there is none.
  It is refused in a workspace whose directory is a worktree itself.
  The repository that joins is kept before anything is made, so the next daemon goes on with that one, and with no worktree that I removed by hand.
- `can_join`, on a workspace in its live state and on its row in the inbox: the repositories that can join it now, which is what a client offers.
- `komrade workspace add-repo`, for me and for an agent in its own workspace.
- In HQ, "Add <repo>" as a command of the palette, a line for the repository on the [card](domains/hq.md#cards), also while nothing in it changed, and its folder in the files at the side.
  The "+" of the tabs has it since [A7](#a7-the-terminal-in-hq).

Depends on: P3.

#### P5. The dialog selects a project

Built.

It delivers:

- [The dialog](domains/hq.md#starting-a-workspace-and-a-session) has one input for [the project and the folder](domains/hq.md#the-project-and-the-folder), a path such as `platform/0.19`, in place of two fields, and no repositories.
  Its list has every project under its factory with its folders below it, and offers a folder that is not there as a new one.
  A new name takes the default set of the project.
- What was remembered of the repositories goes: `[[start.repositories]]` of `hq.toml` is no longer read, and is not written again.

The CLI keeps `--repo`, and `start-workspace` still takes repositories.

Depends on: P2 and P3.

#### P6. The switch of factories

Built.

It delivers:

- [The switch](domains/hq.md#the-switch-of-factories) at the top of the sidebar: "All factories", then each factory with how many things need me, and the dot for another factory.
- The list, `Inbox` with its number, and the search follow it.
- "Factory: <name>" and "Factory: all" in the palette, and opening something of another factory switches there.

The app follows the live state of `fleet`, which says the factory of each project since P2, so the daemon is as it was.

Depends on: P2.

#### P7. A directory that stays

Built.

It delivers:

- Archiving and removing a workspace say when its outer directory stays, with its path and why: it holds something that komrade did not make, or it cannot be removed.
  It is no refusal, and asks nothing.
- The answer of the operation has it, and `komrade workspace` writes it.

HQ says it too when it archives or removes a workspace.

Depends on: P3.

#### H5. The smart input

Built.

It delivers:

- [The input](domains/hq.md#the-smart-input) reads a number and a link, with every case of them.
- Words of a title list the pull requests and the issues that have them, from what is known at once, and from the forge once I stop typing.
- An issue gets its branch in its own repository alone, and [another one joins later](domains/workspaces.md#adding-a-repository).
- What the empty input says in full: "Name, #1234, branch or link" in it, and below it "A name, a number like #1234, a branch, or a GitHub link to a pull request or an issue".

Needs of the daemon:

- To look up a pull request or an issue by its number, in the repositories of a project, on the forge, and from what is known when that gives no answer, with as of when.
  [Nothing of an issue is kept.](open-questions.md#issues-of-a-forge)
- To find the open pull requests and issues of a project by words of their titles, in what is known, and on the forge when it is asked to.
- A forge that is switched off is asked nothing, but for one number when I say so.

Depends on: H4 and [P1 to P6](#projects-in-factories): the dialog it extends is another one after P5.

#### H6. Panes

Built.

It delivers:

- Tabs dragged into [panes](domains/hq.md#terminal-panes), the line between two of them, and their keys.
- "Move the tab right" in the menu of a session.
- The [layout](domains/workspaces.md#its-tabs-and-panes) of each workspace, kept by the daemon, so that every HQ shows the same: its panes, and which tabs are open.

- What was in front in each workspace, remembered by each HQ for itself.

Needs of the daemon: the layouts as a [subject of `workspaces`](architecture/control-plane.md#the-live-state-of-the-layouts), and the operations that change one.
Depends on: A7.

#### H7. Every file at the side

Built.

It delivers:

- `Files` next to `Changed`: every file of the worktrees of the open workspace.
- "List only the changed files" in the palette.
- The files of each worktree, as git tracks them, as the subject [`worktree-files`](architecture/control-plane.md#the-live-state-of-the-files-of-a-worktree) of the feature `workspaces`, which is worked out while a client looks.
- `⌘P`, which finds a file [by its name](domains/hq.md#a-file-by-its-name).

Depends on: H3.

#### `[projects]` leaves

Built.

This is step H8.
It delivers:

- `[projects.<name>]` is [no longer read](domains/workspaces.md#what-is-in-no-project), and the daemon says so once in its log when a config still has it.
  The module `configured_projects` of `komrade_daemon` is gone, with `outside` of the live state of `workspaces`, and the codes that came from it.
- HQ, the picker and the CLI know the projects of the fleet alone, and nothing is adopted by itself.
  A worktree outside every project is in none of them.
- A new shell in a directory is named after its path alone.
- HQ says [what comes next](domains/hq.md#the-inbox-list) on a first start: how a project is declared, and then that `U` lists the worktrees that are not adopted.

Several worktrees are not [adopted](domains/workspaces.md#made-by-komrade-or-adopted) in one go yet.
The old agent factory is something else, and leaves in [step D6](#d6-the-old-factory-leaves).
Depends on: H1, H4 and [P2](#p2-a-factory-has-projects).

#### H9. The top of the window

Built.

It delivers:

- No bar across the window: the list, the main area and the files at the side [start at its top](domains/hq.md#the-window), each with its own head.
- The head of the list has the lights of the window, the switch of factories and "Hide the sidebar"; while the list is hidden, the lights and "Show the sidebar" are at the left of the main area.
- The window moves by its heads.
- Below the list, a source has a line only when it is not current, or while no workspace is known.
- That the daemon does not answer is said above the cards, and [under the head of the main area](domains/hq.md#connection) while the list is hidden.
- A refresh that I asked for is said by a short message at the bottom, "Asking GitHub", and one of the window itself by nothing.

Needs of the daemon: nothing.
Depends on: P6, whose switch is in the head of the list.

### A7. The terminal in HQ

Built.

It delivers:

- The terminal of a session as a [byte stream](architecture/control-plane.md#byte-streams) of the feature `sessions`: bytes out, keys and the size in.
  It is all that this step needed of the daemon: the feature serves [the terminal of a session](domains/sessions.md#the-terminal), which `komrade_machine` attaches to over tmux.
- `komrade_hq_terminal`: a terminal emulator for each session whose tab I looked at, for as long as that tab is open.
  It follows its session over the daemon.
- [The tabs of a workspace](domains/hq.md#the-tabs-of-a-workspace) in one pane, with their keys: a tab for each session, and Changes once I ask for it.
  Nothing keeps which tabs I closed until [H6](#h6-panes): after a restart of HQ every session has its tab again.
- The "+" after the tabs, with a plain shell and "Add <repo>" of [P4](#p4-a-repository-joins-a-workspace).
  An agent in it comes with [B1](#b1-hooks-and-status).
- A workspace with no tab offers a plain shell, and Changes when it has any.
- The menu of a session: open it in my terminal, and [end it](domains/hq.md#ending-a-session), which asks first. Closing its tab ends it too, when komrade started it.
  Moving its tab came with [H6](#h6-panes).
- A session that I start comes to the front with the keys, also the first one of a new workspace.
  In the dialog, a plain shell no longer says "opens in your terminal".
- `T` goes to a tab, and a session has [every key without `⌘`](domains/hq.md#who-gets-the-keys).

Depends on: A5 and [H3](#h3-the-files-at-the-side), after which the main area is free for tabs, and P4 for "Add <repo>".
Its daemon part and the emulator wait for A5 alone, so they can be built next to H1 to H5.
The emulator is `alacritty_terminal`, under Apache-2.0.

## Phase B: status and the Walkie Talkie

### B1. Hooks and status

*Built*: `komrade_agents` with Claude Code, `komrade agent claude` and `komrade hook`, the status in the live state of `sessions`, in `komrade session list` and in `komrade workspace list`, also with `--needs-me`, starting an agent with a session in the daemon, the CLI and HQ, which tell it the text of the issue or the pull request it starts on, resuming its conversation when the terminal starts again, the signs in the picker, and in HQ the signs, the order of the list, `Inbox`, and starting Claude from the dialog and from the "+" after the tabs.
Codex is not built: Tom does not use it.
komrade's skills came with [B2](#b2-mail), which was the first to need it.

Delivers:

- `komrade_agents`: Claude Code as data, used by `komrade_agent_status`, `komrade_machine`, the daemon and the CLI.
- A first session with an agent, a model and a brief, chosen in [the dialog](domains/hq.md#the-first-session) and in the "+" after the tabs of HQ.
  An agent is never started once more by itself.
  The list in the dialog is the one of the mockup: the agents at its left, and what the one I am at is started with at its right.
- `komrade agent <cli>` and `komrade hook`, which says what the agent does with the operation `report-agent`: an agent started by komrade has its hooks, and the address of its session when it has one, for that session alone.
- The [status](domains/sessions.md#status) of a session in the live state of `sessions`, and the roll-up of its workspace, which the inbox works out: the signs on HQ's cards and in the picker, `komrade workspace list --needs-me`, the default order by what needs me, and [`Inbox`](domains/hq.md#the-inbox-is-a-filter) with the sessions that wait for me.

Depends on: A5, on [H4](#h4-the-dialog) and [A7](#a7-the-terminal-in-hq) for its part in HQ, and on [the archive before phase B](#the-archive-before-phase-b).

### B2. Mail

Delivers:

- `komrade_walkie_talkie`, its `_api`, `_server`, `_client` and `_conformance`: messages, mailboxes, safehouses and read state, kept in the archive.
  Built, for mail to a session, to a workspace and to me.
- [`komrade radio`](cli.md#the-walkie-talkie): send, reply, check, list, show and listen.
  Built.
- The skills that teach an agent its mail, how to ask me something, and how to [add a repository](domains/workspaces.md#adding-a-repository) to its workspace.
  Built.

- **Mail follows a session that is renamed.**
  Built: a mailbox and a message name their holder by the ID of the session, so the next session with that name has nothing of it.
- **Requests wait in one queue**, that of the core, and an answer finds whoever waits by its ticket.
  Built. A wait is none of them: it looks, and looks again when something arrived.
- **Whoever waits is woken by the holder of what arrived**, before many agents wait at once.
  Built: a message has only those look again [whose mail it is](domains/walkie-talkie.md#waiting-for-mail).
- **An archive that is damaged for good is told from one that cannot be read now.**
  Built for the mail, the journal and the questions: [none of them asks a damaged archive again and again](domains/reviewing.md#an-archive-that-is-damaged).
- **The main session of a workspace is kept once I can name one** (`set-main-session`).
  Built, with `komrade session main <session>`: an older session that runs its first agent takes over nothing.
- **What a feature does after the bus of the daemon dropped events** is one question for all of them.
  Built for the mail: [it forgets for whom nothing is unread](architecture/events.md#after-missed-events), and whoever waits looks again.
- **An event says that the record of a session became unreadable, or can be read again.**
  Built: `RecordsReadable`, with the next reading of the records.

Depends on: A5.

### B3. Delivery

Delivers:

- Mail [reaches an agent](architecture/agents.md#how-mail-reaches-an-agent) through its hooks: at a tool boundary, when its turn ends, or by waking it.
  Built.
- An agent is [told at the start](architecture/agents.md#what-an-agent-is-told-at-the-start) what session it is in and what mail is.
  Built.
- A session with no agent keeps its mail, and whoever sends it is told that no agent of komrade runs there.
  Built.
- What [the skills](architecture/agents.md#the-skills) say of when to check changes with it: that nothing tells an agent of mail, and that an answer is there the next time it checks.
  Built.
- A wait for mail looks at once when a message was kept although its save failed.
  Built.
- **[Whatever I write to an agent wakes it](domains/walkie-talkie.md#who-is-woken)**, by its writer and not by its type.
  Built.
- **An agent that could not be woken is said to me**, with who asks in a terminal: in HQ, in the menu bar and by `komrade questions`.
  Built, also after the daemon started again.
  - What was seen with Claude Code 2.1.358, in one or two tries each: after eight wakes that follow each other at once it seems to begin no other turn, and one 20 seconds later seems not to count.
    A prompt of mine and the end of a command in the background seem to begin the count anew.
  - komrade leaves that limit alone: it stops two agents that keep each other busy.
- Proposed: the agent's [own send-message tool](open-questions.md#the-agents-own-send-message-tool) is caught by a hook.
- To be seen with a real Claude Code: whether the turn goes on under the same `prompt_id` after a compaction in the middle of it.
  With another one, what was printed right before comes a second time.
- To be seen too: what `Esc` does while the hook at the end of a turn runs, and under which `prompt_id` an agent goes on that a subagent in the background woke.

Not in it: the line that is typed into the terminal of an agent CLI without hooks.
The one agent CLI that komrade starts, Claude Code, has them, so nothing would use it.

Depends on: B1 and B2.

### B4. The Walkie Talkie in HQ

Delivers:

- `komrade_hq_mail`: safehouses, the one that is open, and my reply in it.
  The screens that are made for answering are [step B5](#b5-questions-and-the-briefing).
- The tab Walkie Talkie of a workspace.
- [How a place is reached](open-questions.md#how-a-place-is-reached), because this is the first one.
  Built, with the place, where I read and answer.
- `Listening`, which `komrade radio listen` goes by, in a sans-IO crate: a feature of HQ may not depend on a client.
  Built, as `komrade_walkie_talkie_listening`.

Later:

- Which session may attach to [the bytes](architecture/control-plane.md#byte-streams) of which terminal, a question to Tom.
  Until then every one may, also to the terminal in which I listen.
- `komrade radio listen | head -1` ends with the next message, and not once `head` is gone.

Depends on: B2.

### B5. Questions and the Briefing

The two screens of HQ on which I answer what waits for me: [the Hotline and the Briefing](domains/hq.md#the-hotline-and-the-briefing), of which [`hotline-and-briefing.html`](hotline-and-briefing.html) is an older design.
It lands as several pull requests, in this order.

Delivers:

1. A question says more: what each answer leads to, what is recommended and why, whether it can be turned round, whether the code has to be looked at first, and what waits for it.
   Built with [the questions](#questions) and `komrade ask`, but for the code.
2. Questions, and the state that both screens share: `komrade_hq_questions`.
   Built of it: what is open as a list, as [the questions](domains/questions.md) of the daemon say it, what is decided, the question that I am at, and answering it with all [its keys](domains/hq.md#the-keys-that-answer).
   An answer is held for its 8 seconds in the same crate, and can be taken back or left for later.
   A line in the bar at the top of the window says what is about to leave, wherever no row says it.
   An answer that left can be [changed](domains/hq.md#taking-an-answer-back), in `Decided`.
   What is decided comes from the [decision log](#questions).
   `komrade_hq_shell` gets the place of the Briefing with its keys, `komrade_hq_inbox` the click on "waits for you", and `komrade_hq` sends the answers.
   `⌘Z` takes back an answer that did not leave yet, as a step of the [undo history](#20-undo-and-redo).
3. The Briefing, as a second view of the same crate.
   Built of it: one question after the other, by the keys, the wheel and two fingers, with the same answers as the list.
   What an agent wrote is [drawn as Markdown](domains/hq.md#the-briefing), with its sketches of code.
   Each answer can have one, also from the preview of a dialog, and the skill `ask-user` tells agents to give them.
4. To change an answer that left, with "Change": built.
5. The command that a session wants to run, on its row and in the Briefing: built.
   `komrade_agents` reads it from the hook, and the report of the hook carries it to the list of the questions.
6. What a question is about, the files at a commit and the lines, with the [code in the Briefing](domains/hq.md#the-briefing): built.
   A question can have [its code](domains/questions.md#the-code-it-is-about), the archive keeps it, `komrade ask` takes it, HQ shows it, and the skill `ask-user` tells agents of it.
7. To [delete a question](domains/hq.md#deleting-a-question) from `Decided`: built.

Later:

- [Allowing a command](open-questions.md#allowing-a-command-without-its-terminal) without its terminal, when that is settled.
- The files of the change that a question is about in the Briefing, and the way from there to Changes.
- Gates, with [step D4](#d4-the-board-in-hq).
- A time at which an agent [goes on by itself](open-questions.md#an-agent-that-goes-on-by-itself), when that is settled.
- [One question over everything](open-questions.md#one-question-over-everything), when it is missed.

Depends on: B4, and on B3, because until mail reaches an agent by itself an answer waits until the agent checks.

### Questions

What agents ask of me becomes a feature of its own, [`questions`](domains/questions.md), and leaves the Walkie Talkie.

1. The list: the core, the wire, the server and the client, with `komrade questions` and `komrade answer`.
2. The hook that waits: a dialog of Claude Code comes to the list, and my answer goes back to it.
   With it, the daemon looks at who is at the other end of its socket, so that no agent answers itself.
3. The decision log: a question is kept as soon as it is asked, and with what was answered once it is over, until I delete it, so an open one survives a restart.
4. The questions in HQ with the decision log, and one command to ask with.
   The Walkie Talkie only sends messages then.

*Built today*: all four, and of [how I notice](domains/questions.md#how-i-notice) the number in the menu bar.
That no agent runs where my answer went is said too, in HQ and in the log.

## Phase C: the journal

The design is [the journal](domains/journal.md), from issue 111.

### C1. The first slice

Delivers:

- `komrade_journal`, its `_api`, `_server` and `_client`, in memory.
- The host routes the events of review, workspaces, sessions and the Walkie Talkie into entries, and what `komrade_review_github` asked GitHub, with what it cost.
- `komrade journal`, which prints the tail and follows it.
- An entry when the agent of a session is blocked, waits for me, is done, failed or is gone.

Built, all of it.

Depends on: A5.

### C2. Who asks

Delivers:

- Me and a session as [who asks](architecture/control-plane.md#who-asks).
  They are built, ahead of this step for the mail of [phase B](#phase-b-status-and-the-walkie-talkie): a feature receives the actor with every operation, says of the actor of a stream whether it may follow, and a session proves itself with its token.
- Every command of the CLI that an agent runs, and its hooks, prove their session with its token.
  Built: the commands that speak for a session refuse an agent whose session is not proven, and for the others it [counts as me](architecture/agents.md#who-asks), as before.
- Each feature decides by the actor what it may do.
  Built for the Walkie Talkie, the questions and the journal.
  The sessions, the workspaces, the fleet and review still do for a session what they do for me, until I decided [what an agent may no longer do](open-questions.md#what-a-session-may-ask-for).
- An entry of the journal has its actor from it.
  Built for what starts, ends, is adopted, archived and removed.
- **A machine as who asks comes with [step F2](#f2-the-control-plane-over-the-mesh), and a Komrade with [phase E](#phase-e-komrades)**: nothing can be one before.
  A listener then says who a request without a proof is: me on the Unix socket, and the machine at the other end [over the mesh](architecture/control-plane.md#over-the-mesh), which is never me.
  The actor then says by way of which machine it came.

Depends on: C1 and B1.

### C3. Kept

Delivers:

- The store of the journal, `JournalStore`, and `komrade_journal_conformance`, the check of every such store.
- The entries in the archive, with retention.
- Reading from an entry onward.

Built.

Depends on: C1.

### C4. The journal in HQ

Delivers:

- `Following`, which decides what is printed of a journal that is followed, in `komrade_journal_client`, as a sans-IO module, for whoever cannot take back what it showed.
  Built: it moved there from the CLI.
  HQ does not need it, because each stream begins with the whole tail.
- `komrade_hq_journal`, in four parts:
  1. The place, with the [facts of the tail](domains/journal.md#what-is-built-of-it) as a list, live, and an entry that opens.
     Built.
  2. The [filter](domains/journal.md#what-is-built-of-it), in HQ alone.
     Built.
  3. The [budget of each forge](domains/journal.md#the-budget-of-a-forge).
     Built: the live state of the journal says it, and the head of the place has a meter for each forge.
  4. The conversation: which message an entry replies to is kept, and drawn as a thread.
     Built: an entry of a message keeps and says which one it replies to, and `komrade journal` prints it.
     In HQ an open message has its conversation, and an entry leads to its safehouse, its session, its changes and its workspace.

Depends on: C1.

## Phase D: orchestration

### D1. The core

Delivers:

- `komrade_orchestration` and `komrade_orchestration_conformance`: [missions, tasks, dispatches and gates](domains/orchestration.md), with the brief of a worker and the project of each task.

*Built*, in `komrade_orchestration`: a mission with its tasks and their dependencies, who coordinates it and handing it over, giving a task up and opening it again, and handing a task to a worker and stopping that.
Still to come: what a worker reports, so that a task is done or in review, failed attempts and the breaker, gates, the store with `komrade_orchestration_conformance`, the requests and events, the worker's brief as text, and the board.

Depends on: B3.

### D2. The feature

Delivers:

- `komrade_orchestration_api`, `_server`, `_client`: the feature, with the board of a factory as a subject.
- [`komrade mission`, `task`, `dispatch`, `done`, `gate`, `board`](cli.md#orchestration).
- A dispatch makes a child workspace through the routing, and the skills for a coordinator and for a worker.

Depends on: D1.

### D3. Supervision

Delivers:

- A worker whose turn ends with no report is held once by its stop hook, and then [escalated](domains/orchestration.md) to its coordinator with a reason.
- Three failed attempts stop a task.

Depends on: D2 and B1.

### D4. The board in HQ

Delivers:

- `komrade_hq_board`: the tasks of a factory in columns, the gates that wait for me, and the tab Tasks of a workspace.
- The gates that wait for me on [the Hotline and in the Briefing](domains/hq.md#the-hotline-and-the-briefing).
- Child workspaces nested under their parent in the sidebar.

Depends on: D2.

### D5. Review closes the loop

Delivers:

- The host routes a verdict of review to orchestration: approved completes a task, and changes requested dispatches it again with the review as its brief.
- A review reaches the session that wrote the code as mail.

Depends on: D2 and [step 23](#23-reviews) of the review track, which depends on [step 18](#18-new-since-my-last-look).

### D6. The old factory leaves

Delivers:

- `komrade-factory`, `komrade-orchestrator`, `komrade-issue`, `komrade-workflow`, `komrade-counter`, `komrade-agent` and `komrade-store-sqlite` are removed, with `--orchestrator`, `/api/issues`, and `komrade-api-spec` and `komrade-api-server`, which served nothing else but the health since [step A6](#a6-the-clients).
  `komrade_daemon` serves `GET /api/health` itself from then on.
- The last git parts of `komrade_machine` are deleted: making a worktree for a session, and removing it with the session, which the old factory still does until here.
- `start-session-in-worktree` and `end-session-with-worktree` are removed, with their errors, and with what the daemon does for them.
  `komrade session start` starts a session where I am, and `komrade session rm` ends one, and neither makes nor removes a worktree.

Depends on: D2.

### D7. Tasks from a tracker

Delivers:

- The contract `Tracker` of orchestration, and a task that is [linked to an issue](domains/orchestration.md#where-a-task-comes-from): its tracker, its key, its title and its URL.
- `komrade_orchestration_linear` and `komrade_orchestration_github`: the issues that concern a factory become tasks in its backlog, once each, each with its project.
- `komrade task create --from <issue>`.
- Optional: the state of a task and the link to its pull request flow back to the issue.

The board works with local tasks without this step.

Depends on: D2.

## Phase E: Komrades

### E1. A persona

Delivers:

- `komrade_komrades`, its `_api`, `_server`, `_client` and `_conformance`: a [Komrade](domains/komrades.md) of one factory, declared in the fleet directory, with a home on this machine, woken by mail to its name.
- [`komrade roster`](cli.md#komrades).

Depends on: B2.

### E2. Triggers

Delivers:

- A schedule, and filters on the events that the journal records.
- What waits while a Komrade works.

Depends on: E1 and C2.

### E3. Who works the board

Delivers:

- The setting of a factory: nobody, or one of its Komrades, which wakes when a task is ready and dispatches it.

Depends on: E2 and D2.

### E4. Komrades in HQ

Delivers:

- `komrade_hq_komrades`: each Komrade with what it is doing, its triggers and its missions.
- The workers of a Komrade shown under it in the sidebar.

Depends on: E1.

## Phase F: the fleet

### F1. One trust list

Delivers:

- `komrade_mesh_protocol` and `komrade_mesh`, which replace `komrade-protocol` and `komrade-net`.
- Pairing brings a machine into the fleet directory, and every member trusts it: [proposed](open-questions.md#one-trust-list).
- The directory is brought up to date between machines, and the later write of an entry wins.
- The check `mesh-boundary`.

Depends on: A6.

### F2. The control plane over the mesh

Delivers:

- `komrade_control_mesh`: a daemon serves its features to the fleet and reaches the features of another daemon, with the machine as the one who asks. [Proposed](open-questions.md#the-control-plane-over-the-mesh).

Depends on: F1.

### F3. Machines report and reconcile

Delivers:

- A hub binds a workspace to another machine, which makes it true and writes its status back.
- [Placement](domains/fleet.md#placement): anywhere, a machine by name, or a label. Labels and capacity: `komrade machine label`.
- A machine that does not answer keeps what it last said, shown as old.

Depends on: F2.
What picks the machine is [open](open-questions.md#what-picks-the-machine).

### F4. Hubs elsewhere

Delivers:

- `komrade factory move`: the state of a factory, with that of all its projects, lives on the machine it names.
- My home follows every hub, and passes an operation on to the hub of its factory.
- `komrade_hq_fleet`: the machines, the hubs, pairing.

Depends on: F3.

### F5. Mail across machines

Delivers:

- A message for an address that lives on another machine is handed over until that machine confirms it.
  It comes from the actor who sent it, by way of the machine that hands it over, as [C2](#c2-who-asks) has it.
- A Komrade whose home is another machine.

Depends on: F4 and B3.

### F6. Attach from anywhere

Delivers:

- The terminal of a session on another machine, in HQ's panes and with `komrade attach`.

Depends on: F3 and A7.

### F7. One journal of the fleet

Delivers:

- A reader asks each daemon for the entries after the number it holds, so a machine that was off loses nothing.

Depends on: F2 and C3.

## The review track

These are the steps of the first plan that are not built.
They keep their numbers, and they build on what is there.
Steps 4 and 5 of the first plan are in A6 and A1.
Steps 17, 19, 22, 29 and 30 are [built](#what-is-built), and step 18 waits for nothing that is not built.
Steps 18 and 23 are due before [step D5](#d5-review-closes-the-loop), and the others at any moment that what they depend on allows.
Steps 24, 25 and 27, the sessions feature and the fleet in the inbox, are replaced by phases A and F.
What steps 24 and 25 built ahead of themselves, `open-terminal` and `T`, is [built](#what-is-built), and phase A takes it in.

[The page on changes and items](changes-and-items.html) revised steps 17 to 24 and added steps 29 and 30.
Tom approved it on 2026-12-07, and [what he settled](open-questions.md#by-tom) holds its choices.

### 18. New since my last look

Delivers:

- The [seen mark](domains/reviewing.md#seen-mark) and the [viewed mark](domains/reviewing.md#viewed-mark) in `ChangeMarks`, with `mark-seen`, `unmark-seen`, `mark-viewed` and `unmark-viewed`.
  Each answers with what it replaced.
  This is built.
- Their events: `ChangeSeen` and `FileViewed`, and `ChangeMarkedUnseen` and `FileMarkedUnviewed` for taking one back, in the pattern of `ChangeMarkedUnread`.
  Undo sends each of these operations, so each half of a pair has its event.
  This is built.
- The seen mark names commits: the head I looked at, and the commit it was compared with.
  Review's clone keeps every head that a mark names, and `Clones` gains letting go of a head that no mark names and no pull request has.
  No diff is kept for a mark.
  This is built.
- `komrade_review_diff` works out what is new between two diffs, and the hash of the patch of a file that a viewed mark keeps.
  This is built.
- In `komrade_review`: the diff at the seen mark is read in the clone again, and `files-changed` carries the lines of each file that are new, and which files are viewed.
  When these change alone, `files-marked` says them without the patches.
  This is built.
- In the app: a change opens on its first new file, `New` and `All`, the yellow edge, `2 of 3 new`, `R` for "I have seen this", `V`, and `6 of 14 viewed`.
  `R` sets the read mark at the same head as well, and only ever sets.
  Taking its two marks back comes with undo, in one step.
  This is built.

This is the first version that is used every day.
It works without the internet for every head that was fetched: both diffs are read in review's clone.

Depends on: 17.

### 20. Undo and redo

Delivers:

- [Undo and redo](domains/hq.md#undo-and-redo) in `komrade_hq_shell`: the history in memory, a step as an operation and its inverse, and `⌘Z` and `⇧⌘Z`.
  Built.
- `komrade_hq` sends the inverse that a step names, one at a time, and takes what the answer says was there before.
- It works for the seen mark with the read mark that `R` sets, the viewed marks, the stamps and my answers.
  Built.
  Reading and unreading a change by a key of its own, and the settings, join it as they come.
- The setting [Open a change on](domains/hq.md#settings), with the other settings: Changes opens on the files since my last look, on all files, or on [the overview](#21-the-overview-of-a-pull-request).
  This is built.

Depends on: 18.

### 21. The overview of a pull request

Delivers:

- `komrade_github` reads the description, the checks one by one and the timeline of one pull request.
  *Built.*
- In `komrade_review`: the contract `PullRequestContent`, with its errors, and the forge's part of the [content](domains/reviewing.md#content) in the live state of a change, with how old it is.
  It is read when a change with a pull request gets its first follower, when its forge delivers it as another one while it is followed, and when I refresh while it is followed.
  *Built.*
- `komrade_review_github` fills `PullRequestContent`.
  *Built.*
- The aggregate `KnownContent` and its contract `KnownContentStore`, filled by `komrade_archive_sqlite` and `komrade_review_memory`.
  The content of the pull requests that were read last is kept, as many as a setting of `[review]` says.
  *Built*, as `keep_content`.
- In the app: the real overview, with the description, the stack, the checks and the timeline, and what it says while the forge's part is on its way, old or missing.
  *Built*, in `komrade_hq_change`: `I` opens it over the code, or in place of it, and `S` at the stack.
- *Built.* `komrade_review_conformance` for the stores of review, all of them together, which those in memory and those of `komrade_archive_sqlite` pass.

A change with no pull request has an overview with its stack, and says that no forge knows it.

Depends on: 15 and 16, and on [H3](#h3-the-files-at-the-side) for its panel.

### 23. Reviews

Delivers:

- In `komrade_review`: the draft, threads with their anchors, [stamps](domains/reviewing.md#stamps), suggestions, verdicts and finished reviews, with the diff each was made on, and the [verdict event](architecture/events.md#verdicts) `ChangeReviewed`, which carries the change, the head, the verdict and the moment.
  A finished review is one fact, so it is one event, and whoever routes it matches on its verdict.
- `komrade_review_diff` [places a thread](domains/reviewing.md#where-a-thread-sits) on a new diff, also one on a part of a line, or finds it outdated.
- The aggregate [`ReviewLog`](domains/reviewing.md#review-log) of a change, and its contract `ReviewStore`, a store of the archive filled by `komrade_archive_sqlite`: reviews are kept from the first comment.
- The aggregate [`KeptDiff`](domains/reviewing.md#kept-diff) and its contract `DiffStore`: the diff a review was made on is kept in the archive, so a review outlives review's clones.
- `add-comment`, `change-comment`, `delete-comment`, `reply`, `resolve-thread`, `reopen-thread`, `finish-review`, `review-as-text`, `take-comments-to-send` and `end-sending`.
  `add-comment` takes a stamp with or without a text, and a part of a line as its place.
- Undo and redo for what I do in a draft.
  Finishing a review is not undone.
- In the app: [the stamps](domains/hq.md#stamps) with their letters, the ring, the list, `⇧T` and voice.
- In the app: `C`, the pending comments, the thread under its line, suggestions, [`⇧R` with the three verdicts](domains/hq.md#finishing-a-review), outdated threads in the overview, and my last verdict on the row.
  The inbox hears `LastVerdictChanged` for that, and a review counts as [activity](domains/changes.md#the-last-activity-of-an-item) of its item.

Everything in this step stays in komrade.
No contract of a forge takes a review, so nothing can send one there.

What is there to build on: the patches and the anchors of `komrade_review_diff`, the selection of code by columns in `komrade_hq_change`, sending a note with a request ID, the address of each workspace in the app, whether macOS wants less motion, and the right button on the code.

It is built as these pull requests, in this order, and each leaves komrade working.
What one needs of steps 18, 20 and 21 is said with it, and the others need none of them.

1. **Anchors**, in `komrade_review_diff`: file, sides, lines, columns and their text, and the function that places one in the file at another head, or at its base for old lines.
   The patch only says which side is which.
   Plain functions over text.
   This is built.
2. **The draft with stamps**, in `komrade_review`: `ReviewLog` with one draft, its threads and comments, the nine stamps, what is on its way and how that ends, resolving, what resolves itself, `restore-comment`, and the text for the agent.
   It asks `Clones` for the files that have threads, at each new head and its base, and decides nothing about a file until it is read.
   What the mail refused becomes one with the comment that its place got meanwhile, and both stay when a stamp or words would be lost by that.
   Nothing that needs the place of a thread is done until every thread is placed at the head of now.
   Also `ReviewStore`, in memory.
   `RequestId` moves from `komrade_walkie_talkie` to `komrade_kernel` here.
   `komrade_review` has a type of that name already, the number of what a client asks, which is called `Ticket` from then on, as in `komrade_session`.
   This is built.
   A change that nobody looks at has its threads placed when somebody does again, because review reads no head before that.
3. **Kept**: the table and its migration in `komrade_archive_sqlite`.
   What I do in a draft is answered once its log is saved.
   A log goes when its change has been gone for as long as marks are kept, also when the change has no marks.
   This is built.
4. **Served**: the operations, `end-sending` also for a message that was sent and is damaged, `threads-changed` in the live state of a change, the client, and seeded stamps in `komrade-dev`.
   This is built.
   How long a message may be is written where the mail has it, and the daemon hands it to review.
5. **The letters**, in `komrade_hq_change`: the [marked line](domains/hq.md#the-marked-line) with what ends it, a stamp on that or on the selection, `U`, `⌫`, `C`, `esc`, and the marks in one column and in two.
   What changes for a selection: a click shows it as the mark, a press of a few points is a click, and a push that changes its lines ends it.
   This is built.
   `⌘Z` came with step 20.
   Redo of a new stamp sends `restore-comment`, so it keeps its number.
   *Not built*: when my workspace is removed while I write a comment in it, the list selects another row by itself, and what I go on typing is a command there at once.
   The app cannot tell that yet from a row that I only pass with the keys.
6. **The list and `⇧T`**: the button with the number, the list, sending, resolving and opening again, and the number in the tree.
   From here on stamps can be used, on a line and on selected code.
   `⇧T` follows each change before it takes its stamps: review holds the files of a change that somebody follows, and takes nothing without them.
   What is on its way is sent again to the address it was taken for, also when that workspace ended: only the mail knows whether it went.
   After a restart the app learns that something is on its way from the answer of `take-comments-to-send`, and uses the address in that answer.
   This is built.
   It comes after 8: a log with comments that were sent has to say to whom they went, and one without that cannot be read.
   They go to the workspace unless I pick a session: one that is renamed after that may not resolve what went to its old address.
7. **The ring**: the right button, also on a row of the list, the eight ways, the row under it, and its icons in `komrade_hq_theme`.
   This is built.
   *Not built*: what `V` does, which needs 13.
8. **The agent [resolves a stamp](domains/reviewing.md#what-an-agent-does-with-stamps)**: `resolve-thread` from a session, the command for it with its row in [the CLI](cli.md), and what the text for the agent and the skill `mail` say of it.
   No command lists what is resolved, so an agent that is told to skip it learns that when it resolves one again.
   This is built.
9. **Replies and suggestions** in threads, in five steps:
   1. A thread takes [replies](domains/reviewing.md#threads) in the core and where it is kept, and the text for the agent shows what was said.
      This is built.
   2. Served: the operation that replies, the replies in the live state of a change, and `komrade stamp answer`.
      This is built, and no text for an agent names the command yet.
   3. Suggestions, in the core and served.
      This is built, and nothing in HQ writes or shows one yet.
   4. The thread under its line in HQ, in two parts.
      It comes after the screen of step 18.
      1. [Reading an answer](domains/hq.md#an-answer-under-its-line), with how many wait for me in the list, on its button and on the card of a workspace.
         This is built.
      2. A field to reply, and resolving there.
         From here on the text asks an agent to answer with the command, and in the mail before.
   5. Writing a suggestion in HQ.
10. **`KeptDiff`** and its store.
    This is built, in memory and in the archive.
11. **Finishing a review** with a verdict, `ChangeReviewed`, and my last verdict on the row.
    It needs step 18, because finishing sets the seen mark.
    That is set only after the review log is saved, or a review that was not kept would leave its change marked as seen.
    1. The core and the stores: a finished review with its verdict, its text and its diff, the order in which all that is kept, and the diffs that go because no review names them.
       This is built.
    2. Served: `finish-review` and `review-as-text`, my last verdict in the live state of a change and in the inbox, and `verdict-given` in the journal.
       This is built.
    3. In HQ: [the strip](domains/hq.md#finishing-a-review) that `⇧R` opens, with the three verdicts and a text.
       This is built.
       *Not built*: the agent is sent the stamps alone, and not my verdict or my words.
    4. My last verdict on the row and in the head of the change.
       HQ does not draw that yet.
12. **Outdated threads in the overview.**
    It needs step 21, which builds the overview.
13. **Voice**: what it hears as sans-IO state in `komrade_hq_change`, over a contract that a crate of its own for macOS fills, and a script in tests.
    It comes after the ring, from which `V` works too.
    That part of macOS is for Swift alone, so the crate holds the first Swift of the repository, and the runner that builds the app needs the SDK of macOS 26.

Before the last one, a trial finds out [what has to be known first](domains/hq.md#voice).
It is a small program that is never merged, so it is no pull request, and it needs none of the others.

An agent is handed stamps as any other mail, [by its hooks](#b3-delivery).

Depends on: 18, 20 and 21, each for the pull request that names it alone.

### 26. Merging through a forge

Delivers:

- The contract `PullRequestMerge`, which a forge's adapter may fill, and GitHub's does through `komrade_github`.
- `merge`, with the method that the forge offers me for the repository, offered when the change has a pull request and its forge can be asked.
  *Assumed*: on GitHub that is the one that I used last there, and only else the default of the repository.

Built, without a screen: [merging](domains/changes.md#merging) as a whole, from the port of `komrade_github` to the operations `can-merge` and `merge` and the client of review.
Nothing calls them yet.

Not built:

- The key and the button of HQ, and `m` of the picker.
- The words of the [journal](domains/journal.md) for the two questions to the forge.
  Until then it has the merge that the feed tells of, and not that I asked for it.

It is the one thing review asks a forge to do, and nothing else needs it.

Depends on: 21.

### 28. Forgejo

Delivers:

- `komrade_review_forgejo`: Forgejo as a forge of review.
  Built: what it asks for its feed, over Forgejo's API, compared with what Forgejo 15 and 17 answer.
  Its [feed](domains/changes.md#forgejos-feed) is told: it asks once when it starts to work, and applies the webhooks of its forge after that.
  It fills the content over Forgejo's API.
- `komrade_daemon` serves one route for the webhooks of a forge, on a listener of its own that the home network reaches, checks the signature of each delivery, and hands it to the adapter of its forge.
- `[review.forges."<host>"]` in the global `~/.config/komrade/config.toml`: the kind of a host, its token, and the secret of its webhook.
- `komrade daemon` builds an adapter for each such host.

Nothing in `komrade_review`, the API or the app changes in this step.
Its feed can be built at any moment after step 13, and the content it fills needs the contract of step 21.

Depends on: 13 and 21.

A bot that listens to GitHub's webhooks could later replace the feed of `komrade_review_github`, behind the same contract.
It has no step, and nothing is designed for it.

### 29. Collecting the garbage of review's clones

Nothing of this is built, and nobody has decided when it is worth it: until then a clone only grows.

Delivers:

- The garbage of [review's own clones](domains/changes.md#reviews-own-clone) is collected: the commits of the heads that review [let go of](#18-new-since-my-last-look).
  Open: who does it, git or `komrade_review_git`, and when.
- The clone of a repository of which review knows no change and no mark goes, or its heads do.
  Review never asks such a clone today.
- The heads that nothing needs go while the daemon runs too.
  An agent leaves a ref for each commit that it makes, since every unread local head is [fetched ahead](domains/reviewing.md#content), and review lets go of them only once in each run of the daemon.
- A mark that is set or put back keeps its head under a ref again.
  Today it is enough that the clone holds the commit, which it does also without a ref: once garbage is collected, undo would set a mark that names a commit that is gone.
- A comment that needs a file of a head that was let go of waits until that head is fetched again.

Depends on: 18.
