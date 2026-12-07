# AGENTS.md

This file provides guidance to coding agents working with code in this repository.

## Build & Test

```bash
cargo build                           # debug build
cargo build --release                 # optimized release build
cargo test                            # all tests, all crates
cargo test -p komrade-machine         # single crate
cargo test -p komrade-machine session # tests matching "session" in komrade-machine
cargo clippy                          # lint
cargo fmt                             # format
cargo install --path komrade          # install binary
```

Rust 1.100.1 toolchain, 2024 edition. See `rust-toolchain.toml`.

## Architecture

See `docs/specs/` for the design: the town plan, the domains, the architecture (sessions in tmux, machines and the mesh, the control plane, events, identity, the crate layout), the coding guidelines, the build plan of komrade HQ and the open questions.

Libraries live under `crates/`; the deliverables stay at the top level.

New crates follow `docs/specs/architecture/crates.md`.
Their names use underscores, and each directory carries the full crate name, nested per group: `crates/komrade_review/komrade_review_api`.
Their logic lives in sans-IO crates, with the IO in thin adapter crates around them.
The crates below exist today and keep their hyphenated names.

**Deliverables (top level)**

- **komrade** — The `komrade` binary: the CLI (clap derive, calls the application crates, formats output) and `komrade daemon`, which builds the real parts (machine client, on-disk store) and runs `komrade-daemon`. The daemon is API-only by default; `--console` serves the console and `--orchestrator` runs the reconciler. `komrade daemon install` runs it as a per-user service (launchd agent or systemd user unit) and `komrade daemon uninstall` removes it. `komrade menubar install` does the same for the menu bar item. `komrade machine pair|add|list|rm` manage the machines the daemon reaches and the ones that may connect to it, through the daemon (`/api/machines` and `/api/pair`, on its Unix socket only, not on its TCP listener); adding a machine lets the one that adds reach the one that is added, not the other way; without `[daemon] relay_url` the daemon is local: it has no key, joins no mesh and `/api/machines` answers 503; with it the daemon joins the mesh through that relay, serves before it has joined, starts when that relay does not answer or when it cannot join the mesh at all (`/api/machines` then answers 503), and exits with an error when the URL is not one or when `machines.toml` cannot be read (a name in it that is none counts). On startup the daemon writes the projects' repo codes to `repo-codes` in the state directory, for scripts. It serves the control plane on its Unix socket with review mounted over its two sources (`komrade/src/cmd/review.rs`): the daemon's `CheckoutReporter` for the rows, a `GitHubFeed` over a `GitHubClient` for the pull requests, with `[review] pull_request_limit` of the user's config, and `GitClones` in `review/clones` of the data directory for the commits and the diffs, which get in to every forge as the user's own git does, with nothing added by komrade (`Access::User`; no setting chooses komrade's own access yet); nothing reaches GitHub until someone follows review. What review keeps is in the workspace of the daemon, `SqliteWorkspace` over `workspace.db` in the data directory: the daemon exits with an error when that database cannot be opened, and one process has it open at a time. The `embed-console` feature bakes the release console into the binary.
- **komrade-dev** — The `komrade-dev` binary: builds seeded sessions and an in-memory store and runs `komrade-daemon`, for development (`just dev`). It mounts review over `komrade_review_memory` (`DevReview`, in `komrade-dev/src/review.rs`), on a `MemoryBus`: seeded rows, some with nothing attached, and seeded pull requests fill the whole inbox, with no session or worktree behind them, and clones in memory hold the head of each pull request of a row, with the patches of `komrade-dev/seeds/`. Its workspace context is its own, `DevWorkspace` (`komrade-dev/src/workspace.rs`), over the stores in memory: what review keeps is gone when it stops.
- **komrade-menubar** — The `komrade-menubar` binary, macOS only: an item in the menu bar showing whether the daemon is active, idle or not running. It asks the daemon's health endpoint every two seconds, which does not count as activity. Its menu sends `POST /api/polling`: start polling, stop it until the next read of the overview, and disable or enable polling GitHub. AppKit through `objc2`, on the main thread, with no other thread.

- **komrade_hq** — The `komrade_hq` binary, macOS only for now: komrade HQ, the desktop app, on `gpui` and `gpui-component`, in the look of the mockup `docs/specs/pr-review-v2.html`. It is the composition root of the app: its sans-IO module `hq` holds the shell and every feature side by side as one state (`Hq::handle(input, now) -> Vec<Effect>`, `Hq::view()`), hands each input to whom it concerns, and routes what a feature says happened to the inputs of the others in one exhaustive `match` (`route(Event) -> Vec<Routed>`): the row that the inbox selects is the row that the change shows and names the change that the shell looks at, and the search field that takes the keys is where the shell has them. Its window (`HqWindow`) draws the views of the features (`InboxPane`, `ChangePane`) between its own title bar and hints, hands the state keys, clicks and the width of the code, and runs its effects: it follows the live stream of review on the daemon's Unix socket (`--socket`, the real daemon's by default) through `komrade_review_client`, on a Tokio runtime of its own thread (`follow`), follows the stream of the change that the selected row names (`Effect::LookAt`, a `ChangeName` from the repository and the branch of the row) and lets go of it when the selection leaves that row, which is how review learns what I look at, and sends `refresh` when its window comes to the front. A stream of a change that ends by itself is opened again, and one of a change that review does not know is not. Over a daemon the change shows the real files of the selected row, or why there are none. `--fixtures` shows the inbox that `komrade_hq_inbox` holds itself, with what `komrade_hq_change` says its changes hold, joined by their `ChangeRef`, and no daemon. It decides nothing that a feature can decide. With the `screenshot` feature, `--screenshot <file>` draws the window into an image and quits, after pressing `--keys`, at `--size`, and with its diff laid out as `--diff unified` or `--diff split` says (`just hq-screenshot`): it is how the window is compared with the mockup. It is headless (`draw`): no window opens and nothing shows on the screen or takes the keys, because the app then runs on gpui's test platform (`HeadlessAppContext`), with the text system of the machine and each frame rendered through Metal into a texture. Never run `komrade_hq` without `--screenshot` from a script or an agent: that opens a real window.

**Sessions in tmux** (the machine layer: sessions on one machine)

- **komrade-machine** — The machine layer's application layer: client API, config, worktrees, git, branch naming; runs sessions. Its `workspace` module finds worktrees across repositories in the configured projects (`[projects.<name>]` with `paths` and `aliases`) and caches them (`WorkspaceCache`). A `Project` owns its name (a `ProjectName`) and its aliases; a directory that its paths match (`ProjectDir`) only names its project and holds what a `*` matched, so what it is called (`ProjectDir::name`, `cruxy/komrade`, and `Workspace::aliases_of`, `cx/komrade` under an alias) is worked out where it is needed and stored nowhere; the most specific pattern says whose directory it is. A `Workspace` holds the projects by name, the worktrees of each project directory (`WorktreeGroup`) and the worktrees in none. A project's name stands in for its path, also in the names of new tmux shells (`gmq/main`). A project that is one repository may name it (`repo`, a `GitRepoUrl`); its name and aliases are then codes for it (`RepoCode`, as in `kp#12`).
- **komrade-session** — Session domain: `Session`, matching (`SessionMatch`), the `SessionStore` port and the on-disk `Registry`.
- **komrade-git** — Git backend abstraction: `GitBackend` trait, `GitoxideBackend` (production), `MockGitBackend` (testing), and `GitRepoUrl`, a repository's web address on any forge. The backend is also the factory of the bare clones that komrade keeps for itself, as `PtyBackend` is of a `Pty`: `GitBackend::open_clone(path, access)` hands out its `Clone`, a `GitClone` (the handle); a backend behind `dyn` opens none. `GitoxideBackend` opens a `GitoxideClone`, on gitoxide alone (no `git` command is started for it), and `MockGitBackend` a `MockGitClone` in memory, which holds what it is told the remotes have and writes each fetch down. Opening a clone writes nothing; its first fetch makes it. `GitoxideBackend::without_repository()` is a backend in no repository, for a process that only opens clones: everything else it is asked fails with `GitError::NotARepository`. A `GitClone` has `fetch` (refs of an address, never asking for a password; `FetchError` says whether the address is unreachable, a ref is not there, or komrade has no access of its own), `keep` (a commit under a ref), `commit`, `merge_base`, `commits_between` and `diff` (the patch that `git diff` writes, from the module `gitoxide_clone::patch`). A fetch gets in as the clone's `Access` says: `User`, the default, is the user's own git configuration as it is, with nothing added, and `Own(OwnAccess)` is a token or an ssh key with its known hosts that komrade holds for itself, with none of the user's configuration, ssh setup or agent, or `NotConfigured`.
- **komrade-pty** — PTY backend abstraction: `PtyBackend` trait (factory), `Pty` trait (session handle), `PtyName` newtype, mocks for testing. A session is found by name (`connect`) or by the directory it belongs to (`connect_at`).
- **komrade-tmux** — Tmux integration: tmux command wrappers, `TmuxPtyBackend` (each komrade session is a tmux session on the default server), window traits.
- **komrade-github** — GitHub pull requests through the `gh` CLI: the `PullRequestSource` port, `GhCli`, and the `PullRequests` cache the daemon keeps fresh. Next to it, for review: the `GitHubApi` port and `GitHubClient`, one GraphQL query (`src/api/pull_requests.graphql`) for the open pull requests that concern the login, each whole with its checks and its place in the stack GitHub keeps it in (`StackPlace`), over one HTTP client with the token `gh auth token` hands out.
- **komrade-check-git** — Git status checks used to report session state.
- **komrade-session-picker** — The `komrade session pick` terminal UI (ratatui): sessions and worktrees listed per project, under its name, by their path below it (per parent directory outside every project), then the tmux sessions komrade did not start with a preview of their pane, vim keys, a dialog to start a session. What was opened last (`[picker] recent`, 5 by default; remembered in `recent.toml` in the data directory by its `RecentlyOpened`) is listed once more on top. `--new` opens it on that dialog, in the project of the directory it runs in, as soon as that is listed; esc then quits. `/` searches by words in any order, over each row's path, its project's name and aliases, branch, prompt and pull request. Returns a `Choice`; the binary executes it. It opens at once and stays current: everything it lists comes in through its `PickerSource` port, read on a background thread again and again; what it does without closing (`x` cleans build directories, `d` deletes a session or worktree, `D` deletes it even when work would be lost, and deletes a repository's own clone whole, `.git` included, only once its name is typed and never among marked rows, where `d` refuses it, `m` merges a pull request; on the rows marked with space, or with `M` for every row whose pull request is merged, when there are any, after one question) goes out through its `PickerActions` port; the binary fills it from the registry and the daemon's overview, or scans the workspace itself when no daemon answers. The picker lists items of its own (`PickerData`, `PickerProject`, `PickerWorktree`) and knows nothing of `komrade-machine`: the binary maps the overview or the workspace into them (`komrade/src/cmd/pick.rs`), a project directory with the names it is shown and found by.

**API**

- **komrade-api-spec** — Serde wire types (`SessionSummary`, `IssueSummary`, `Overview`, `Event`, `ErrorResponse`). Has its own copies of `IssueNumber`/`IssueTitle`/`PhaseId`; never shares domain types. Depends only on serde and kernel.
- **komrade-api-server** — HTTP layer over a `ServerOps` port trait it owns; depends on api-spec only. Routes under `/api`, plus an SSE event stream.
- **komrade-api-client** — Typed HTTP client (WASM-compatible) mirroring the server; re-exports the spec types so consumers depend on the client alone.

**Control plane** (`crates/komrade_control/`; see `docs/specs/architecture/control-plane.md`; the daemon serves it on its Unix socket)

- **komrade_control_api** — The types every feature shares: `Feature`, `Operation`, `AnyOperation`, `OperationRequest`, `RequestError`, `StreamMessage` (snapshot, change, resync), `Revision` and `RunId`, and `Subject`: one kind of thing of a feature that a client looks at closely (a change of review), with what names one (`Name`, which travels as the query of its stream) and the state and the change of its own stream. Knows no feature.
- **komrade_control_server** — `POST /api/<feature>/operations` and the `GET /api/<feature>/stream` WebSocket on a Unix socket: a feature implements `FeatureServer` and publishes its changes on a `Publisher`, and is mounted on a `ControlPlane`, whose `into_router` the daemon merges into its socket router (`ControlServer` serves it alone, for tests). Keeps a backlog per follower and sends a resync when it overflows, pings followers, counts them, answers `501` for a feature that is not mounted. Next to it, `GET /api/<feature>/subjects/<kind>/stream?<name>` for each kind of subject that a feature mounts (`ControlPlane::mount_subject`, a `SubjectServer`): the feature publishes the changes of every subject of the kind on one `SubjectPublisher`, by name, and the server follows, counts and keeps a backlog for each subject by itself; a subject that the feature does not know (`SubjectSnapshotError::NotKnown`) ends its stream with the close code `SUBJECT_NOT_KNOWN`.
- **komrade_control_client** — `ControlClient::send` (answer or the operation's own error, a `SendError` for the transport), `follow` (a `LiveStream`, which does not reconnect) and `follow_subject` (a `SubjectStream`, open for as long as the client looks at that subject), over the daemon's Unix socket.

**Daemon**

- **komrade-daemon** — Everything a daemon embeds, assembled from injected parts: the adapters binding `ServerOps` to the machine and factory layers (`CoreServer`), the orchestrator's in-process `Machines` port and its `Reconciler`, the machine overview (`CoreOverview`) and the `OverviewRefresher` keeping its cache fresh while someone reads it (the daemon goes idle once nobody has read it for `[daemon] idle_after`, 15 minutes by default), the service definitions and their installation (`Service`, `ServiceKind`, `ServiceManager`), `GET /api/health` reporting whether it is active or idle and whether it polls GitHub, `CoreMachines` (the API's machines over the injected `Mesh`), `Polling` (what it was last told to poll, kept in `polling.toml` in the data directory; while GitHub is not polled it is asked once when someone starts reading the overview), the domain ⇄ wire mapping, the event bus of today's API, and serving the API plus the console (a directory, or the embedded bundle behind `embed-console`). Never builds its own parts. `Control` is the control plane it serves on its Unix socket alone, never on the TCP listener: `Control::with_review(config, context, bus)` mounts review from the parts it is handed, with the stream of each of its changes, and is the composition root of the features' events, `FeatureEvent`, which holds review's `ReviewEvent` alone until the sessions feature exists. One exhaustive `match` in `control.rs` routes them. `CheckoutReporter` (`checkouts.rs`, handed out by `CoreServer::new`) is review's source of rows for this machine, a `RowSource`: it states a row for every worktree the overview knows, as the session picker lists them (group = its project, attached = the worktree, its sessions and its branch, under the row of the session that started it), when it is first followed and each time the overview's `EventBus` says that its data changed. It reads the workspace cache and the session registry as the overview does, reads the `origin` of a clone once to name its repository, and has no timer; the overview itself is not changed.

**Review**

- **komrade_review** — Review as a sans-IO state machine (`Review::handle(input, now) -> Vec<Output>`). Its `Inbox` is a generic view that a screen is built from: `sources` with a status each, and `Group { id, title, rows }` of `Row { id, title, badges, attachments, children }`, where an `Attachment` is a session, a worktree, a branch, a pull request or the place of the row's branch in its stack (`StackPlace`), and a row needs none. Sources map their own data into it: a `RowSource` is a stream whose `next` yields `RowsStated` (the whole set of one source and the moment it is as of; the same set twice changes nothing, an older one is left out), and a `PullRequestFeed` (`work`, `rest`, `look_at`, `ask_now`, `next`) delivers the whole of one forge, by its `ForgeHost`. Review's own logic keys on the branch attached to a row, a `ChangeId`: it attaches the pull request of that branch and hangs its stack under the row; a pull request makes no row of a group. The place in a stack is the forge's where the forge keeps stacks (`ForgeStack` on a `PullRequestSummary`, with what names the stack there), and counted from the bases otherwise. Holds its value objects, both contracts with their errors, the requests of clients (`Request`, answered by `Output::Answer`), and its events, `ReviewEvent`. It reads no working tree. A client that looks at one change follows it: `Input::ChangeFollowersChanged` says how many do, a change is known while a row of the inbox names its branch (the rows of a stack among them), `Review::content` is what one is now (`ChangeContent`: its `ChangeSummary`, which is its base, its pull request, its place in its stack and how current its forge is), `Output::PublishChange` says what became of a followed one (`ChangeUpdate`, or that it left), and `Output::LookAt` hands each forge the pull requests (`PullRequestId`) that someone follows, the whole set each time it changes, which `PullRequestFeed::look_at` takes. A third contract, `Clones`, is review's own clones: `fetch` has a head (`HeadToFetch`: a repository, where git finds the head, its commit and its base branch) in the clone of its repository and answers with its `CommitRange`, the head and the merge base it is compared with, and `read` gives the commits and the patch of a range (`ChangeDiff`); `FetchError` and `ReadError` are their errors. While a change with a pull request is followed, review asks for its head (`Output::Fetch`: when it gets its first follower, when its head moves, and on a refresh when the commits were not there) and takes the answer (`Input::Fetched`, `Input::FetchFailed`); `ChangeContent::files` says how they stand (`ChangeFiles`: no pull request, fetching, ready with `FilesAtHead`, or unavailable and why), each `ChangedFile` with its own patch, which `komrade_review_diff` cuts out of the diff. It keeps the files of `ReviewConfig::KEPT_CHANGES` changes after their last follower left. What one forge last said is an aggregate root, `KnownPullRequests`: the host that names it, the pull requests of its last delivery, and how the last question to it ended (the `SourceStatus` of the forge). Its store is the contract `KnownPullRequestsStore` (`load` every root, `save` one, `remove` one; `KnownPullRequestsStoreError`), and `ReviewStores` is every store of review as one trait with an associated type for each. Review says to save a root each time a delivery or a failure changes it (`Output::SaveKnownPullRequests`), and starts from the roots that were kept (`Input::KnownPullRequestsLoaded`, which replaces nothing that a forge said in this run): a forge that cannot be asked shows what it last said, as of that moment. The rows of a source are not kept. In `crates/komrade_review/`, the first group directory.
- **komrade_review_diff** — The diff as plain functions over text, sans-IO and with no state: `Patch::parse` reads a patch in the unified format, as git writes it, into its files (`FilePatch`, with a `FileStatus`), their hunks (`Hunk`) and their lines, and fails with a `PatchError` on a hunk that has other lines than its header counts; `Patch::split` gives each file with the part of the text that is about it, a patch of that file alone; `Hunk::laid_out(Layout)` gives the rows of a hunk in one column or in two, with a removed line next to the line that replaced it. Review and the app both use it.
- **komrade_review_api** — What review says over the control plane, as types of its own: the feature `Review`, its operations (`refresh`), and the inbox as live state: the same generic shape as review's (`Inbox`, `Source`, `Group`, `Row`, `Attachment`, whose unknown kinds read as `Unknown`), and `InboxChange` (`sources-changed`, `group-changed`, `group-removed`), with `changes_to` and `apply`. Its tests fix the JSON. Each change is a subject, `Change`: named by a `ChangeName` (its repository and its branch, as the `branch` attachment says them), with `ChangeContent` as its live state and `ContentChange` (`pull-request-changed`, `files-changed`, `left`) as what one part of it is now; `ChangeFiles` is the commits and the files of the change at its head, each `ChangedFile` with its patch, or why they are not there (`FetchFailure`).
- **komrade_review_server** — The one task that owns `Review` (`ReviewServer::start(context, run)`), over a `ReviewContext` (the sources of rows by name and the forges by host, each `Titled`, review's `Clones`, and its stores, a `ReviewStores`); it follows each of them, and asks the clones for a head on a task of its own, never on the task of review. It loads what the stores kept of each forge before it takes anything else, and saves a root on the task of review, in the order in which review said so; a store that fails is logged, and review goes on. `ReviewServer` is the `FeatureServer` the control plane mounts, and `ReviewEvents` hands out review's events. Maps review's types to the wire's. It is also the `SubjectServer` of the changes: it tells review how many follow each, answers a follower with what the change is now (`NotKnown` for one that no row names), and publishes what became of it under a revision of that change.
- **komrade_review_client** — `ReviewClient`: `refresh`, `follow` and `follow_change` (the stream of one change, a `ChangeStream`), over a `ControlClient`; re-exports the wire types.
- **komrade_review_memory** — `MemoryFeed`, the feed of a forge in memory, from a list, which delivers again when someone starts to look at a pull request and says what it was told to look at (`looked_at`), `MemoryRows`, a source of rows that states what it is told, `MemoryClones`, review's clones from the heads they are told to hold (`MemoryHead`), which fetch nothing, and `MemoryStores`, review's stores in memory (`MemoryKnownPullRequestsStore`; `unavailable` is stores that fail whatever they are asked): for tests and `komrade-dev`. A clone is the same part.
- **komrade_review_git** — Review's own clones on disk: `GitClones::new(git, GitClonesConfiguration)` fills `Clones` over the `GitBackend` it is handed (`GitClones<G>`), and speaks to git through `GitBackend::open_clone` and `GitClone` of `komrade-git` alone, so its tests run over `MockGitBackend` as well as over repositories in a temporary directory; one bare clone for each repository below the directory it is handed (`<host>/<owner>/<name>.git`). A head is fetched once, from the address and the ref its forge names, with its base branch, and kept under `refs/komrade/heads/<commit>`; the base is kept under `refs/komrade/bases/<branch>`; a head that is held needs no network. `GitClonesConfiguration::access` says how a fetch gets in to each forge, by host (`Access`, `User` when nothing is said). It works on Tokio's blocking pool, one fetch at a time into one clone. It reads no working tree and writes into no clone of the user. Where a clone is and what its refs are called is the sans-IO module `layout`.
- **komrade_review_github** — GitHub as a forge of review: `GitHubFeed::start(github, config)` fills `PullRequestFeed` over a `GitHubApi` of `komrade-github`. It asks in rounds, when it is told to work after a rest and when it is asked now, never by the clock: both lists, page after page up to `review.pull_request_limit`, then one delivery of the whole set. Which questions an event leads to and what an answer changes is the sans-IO module `feed`; `adapter` is the task that asks.

**Workspace** (`crates/komrade_workspace/`; where a daemon keeps what it must not lose; see "The workspace context" in `docs/specs/architecture/crates.md`)

- **komrade_workspace** — `WorkspaceContext`, the one trait that requires the stores trait of every feature: `ReviewStores` today, the factory's later. Sans-IO, and it holds no store, no logic and no implementation. A feature is handed the context as its own stores trait, and no feature depends on this crate.
- **komrade_workspace_sqlite** — The stores of a workspace in one SQLite database, on `turso`: `SqliteWorkspace::open(path)` is the context over the file, and makes the tables that are not there. `SqliteKnownPullRequestsStore` fills `KnownPullRequestsStore` in the table `review_known_pull_requests`, one row for each root: the host of the forge, and the root as one JSON document of the crate's own types (the sans-IO module `kept`, whose tests fix the JSON), so a save is one statement. A row that this build cannot read is left out and logged. `OpenWorkspaceError` says why a database was not opened. It does not build on `komrade-store-sqlite`.

**HQ** (`crates/komrade_hq/`; the desktop app, whose binary `komrade_hq` is at the top level; see `docs/specs/domains/hq.md`)

A feature of the app is one crate that holds its state and its view. The state is sans-IO (`handle(input) -> Vec<Event>`, with `view()` a value it holds); the view is the module `ui`, drawn with gpui behind the cargo feature `ui`, on macOS only, and `cargo xtask sans-io` reads the crate with that feature off (`io_features` in its manifest). Features never name each other: each states a closed enum of events, and `komrade_hq` routes them.

- **komrade_hq_shell** — What every feature shares, and the state that belongs to none, sans-IO: `Shell::handle(input, now) -> Vec<ShellEffect>` holds which screen is in front (`Screen`, one today; back and forward go there), where the keys are (`Focus`: the window, where a key is a command, or a text field), and how each live stream stands (`Stream`: the inbox, and the change that the window looks at; `Connection`, when it was last heard). It is told which change the window looks at (`ShellInput::Looked`) and asks for its stream (`ShellEffect::LookAt`), again when that stream ends by itself. It holds the words of a keymap (`Binding<C>`, `command_for`) and of the hints (`Hint`, whose `HintKind` puts the keys that move before the keys that act), and what the window says of a stream and a moment (`words`). It also holds what names the things that features tell each other of: `RowId`, `ChangeRef` (a `Repository` of `komrade-kernel` and a branch), `PullRequestRef` (a `Repository` and a number) and `FilePath`; no event carries a bare text or number. It knows no feature.
- **komrade_hq_inbox** — The inbox: `InboxState` holds the inbox as review's wire types (`komrade_review_api`), drops a change that is not later than what it holds, keeps the selection on its row through changes and resyncs, and lists the rows that a search (words in any order) and a filter keep, with a stack kept whole. `InboxView` is the list, the strip of the selected row and where the selection is. Its events (`InboxEvent`) say that the selection came to another row, with the change that row names when a branch is attached to it (`SelectedRow`), and that the keys went into the search field or left it. `KEYMAP` is its keys as data, and `fixtures` is an inbox in the shape of the mockup's, as review would state it, with neutral names. `ui`: `InboxPane` (the list, its search field, its sources) and `strip`.
- **komrade_hq_change** — What a row changes: `ChangeState` is told which row to show (`Subject`: none, a row that names no branch, or a row and the `ChangeRef` it names) and takes the messages of the stream of each change as review's wire types (`ChangeMessage`), holding what each change said by its `ChangeRef`, so a change that is shown again is there at once. It shows it as `ChangeView`: why there are no files (the row names no branch, review said nothing yet, no pull request, fetching, or unavailable and why, which `words::no_files` says with how the stream stands), or the files under their folders, the file I am at (`N` and `P`, or its path), and its diff laid out in one column or two, as I chose (`DiffStyle`) or in two when the code is `SPLIT_FROM_COLUMNS` wide. A file that a tool wrote, told by its path (`GENERATED`: lockfiles and what tools emit), starts collapsed, with its header and no lines, and `X` or a click shows them (`Fold`); a diff of more than `HIGHLIGHTED_UP_TO_LINES` lines is drawn in one colour (`Syntax`). What a change does to its files is worked out once, when they arrive, and an input renews only the part of the view it changes; each diff has a `DiffKey`, by which the view knows the one it painted. Its event (`ChangeEvent`) says that I came to another file. `KEYMAP` is its keys as data, and `fixtures` is what each change of the inbox's fixtures holds, as the first message of its stream. `ui`: `ChangePane`, the file tree and the diff, both drawn row by row, only the rows in sight, with the colours of its syntax from the highlighter of `gpui-component` (tree-sitter, one cargo feature for each language the app reads) and the syntax tokens of the theme.
- **komrade_hq_theme** — The look that every view shares, macOS only: every colour of the mockup as a named token and its fonts (`Theme`), its icons (`Icon`, `Assets`) and its small elements (`bits`). `komrade_hq` installs it.

**Events**

- **komrade_events** — The seam of the event bus: the `Bus` and `Subscription` contracts, and `MemoryBus`. Knows no event; a bus on Redis or Kafka would be another implementation.

**Shared**

- **komrade-kernel** — Identifiers shared across layers and specs (`SessionId`, `MachineName`, and `Repository`, read from the URL of a remote) only; domain types live with their domain.
- **komrade-net** — The mesh, and the only crate that knows iroh: a daemon's `Identity` (its secret key, `secret.key` in the data directory), the `Machines` it knows (`machines.toml` in the config directory, each under a `MachineName` of `komrade-kernel`, `outbound` when this daemon added it and `inbound` when it added this daemon and so may connect), `PairTicket`, and the `Mesh` that answers trusted machines, pairs with new ones and asks a machine whether it is there. It moves the bytes of `komrade-protocol` and does not know what they say. Its `testnet` feature gives tests a relay inside the process (`Testnet`).
- **komrade-protocol** — What machines say to each other and how it is written as bytes (postcard): `PairRequest`, `PairAnswer`, `PairRefused` and the ALPN they are spoken under. Knows nothing of iroh; speaking another protocol is replacing this crate.
- **komrade-dirs** — `KomradeDirs` (config, data, state, runtime) and `RepoDir`; `review_clones` is the directory of review's own clones, `review/clones` in the data directory, and `workspace_database` is the database of the workspace, `workspace.db` there; state is `~/.local/state/komrade` on every platform, so scripts find what is written there; binaries resolve them, libraries take paths.
- **komrade-logging** — Shared tracing/logging setup (`komrade_logging::init()`).
- **kibernetika-apimachinery** — Kubernetes-like resources: the `Resource` trait and the `ObjectMeta` every resource carries (`deletion_timestamp`, `finalizers`). For the fleet: the resources of the declared fleet build on it (`docs/specs/architecture/fleet.md`).
- **kibernetika-controller-runtime** — Kubernetes-like controllers: the `Controller` trait, `run` (a level-triggered reconcile loop) and `Nudge`. For the fleet: each daemon's controllers run on it.

**Being dropped** (the build plan in `docs/specs/plan.md` removes them; add nothing to them)

- **komrade-console** — Dioxus/WASM web console; talks to the daemon via `komrade-api-client`. The native desktop app, `komrade_hq`, replaces it.
- **komrade-tmux-layout** — KDL-based tmux layout parsing. Nothing applies a layout any more.

**Future: the agent software factory** (kept in the repository; not relevant yet, and nothing new builds on them)

`komrade-factory` (issue commands, `Dispatcher`, `Has*` capability traits, `UseCaseEvent`), `komrade-orchestrator` (the issue `Controller` over its `Machines` and `AgentCatalog` ports), `komrade-agent` (agent definitions, and the `Harness` that turns one into a `ShellCommand`), `komrade-issue`, `komrade-workflow`, `komrade-store-sqlite` and `komrade-counter`.
The daemon still wires them in (`komrade start`, `--orchestrator`, `/api/issues`).

### Key design principle

`komrade-machine` holds the logic of sessions. The CLI and the daemon (both in `komrade`, the daemon via `komrade-daemon`) are thin adapters over it — the CLI in-process, the daemon over HTTP. All session orchestration (config loading, git operations, worktree creation, session management) lives in `Client` in `komrade-machine`.

New logic, such as komrade HQ's, goes into sans-IO crates: no sockets, files, processes, clocks or async code, with inputs and the time handed in. See `docs/specs/architecture/crates.md`.

Features never name each other: what one tells another is an event, a closed enum in the feature's sans-IO crate, and the composition root (`komrade-daemon`) routes it. See `docs/specs/architecture/events.md`.

### Dependency injection via Context trait

`Client<C: Context>` is generic over a `Context` trait that provides:
- `Git: GitBackend` — git operations (gitoxide in production, mock in tests)
- `Sessions: SessionStore` — session persistence (file registry in production, mock in tests)
- `Pty: PtyBackend` — session processes (tmux sessions on the default server in production, `MockPtyBackend` in tests)

This is the primary testing seam. See `crates/komrade-machine/src/client/mod.rs`.

### Client operations pattern

Each operation (start, open, rm, prune) is a separate module under `crates/komrade-machine/src/client/` with:
- An `Opts` struct (input options)
- An `Output` struct (return value)
- An `Error` enum (operation-specific errors)
- A method on `Client<C>`

### Session storage

- Central registry: `~/.local/share/komrade/sessions/<id>.toml`
- Local session file: `.komrade.local.toml` in each worktree
- Sessions matched by: ID prefix, directory name, branch, prompt words

### Config precedence

1. CLI flags (highest)
2. Repo `.komrade.toml`
3. Parent repo `.komrade.toml` (if in worktree)
4. `~/.config/komrade/config.toml` (user defaults)

## Conventions

### Error handling

Use `thiserror` for error types + the `exn` crate to carry one error over the one that caused it. The full rules, and how they fit `exn`, are in `docs/specs/guidelines/errors.md`. In short:

- A value object has its own error: `BranchName` → `BranchNameError`, returned plain from its constructor, `TryFrom` and `FromStr`.
- A module has its own errors at its API boundary, with one variant per case the caller decides on.
- An error does not wrap another error: no `#[from]` and no `#[source]`. Always use `or_raise()`, which keeps the cause next to the error, in `exn`'s tree.
- A caller decides on the error it was given (`&*exn`), never on a frame below it.

```rust
use komrade_machine::prelude::*;  // re-exports exn::{Exn, Result, ResultExt, OptionExt, bail}

self.git.branch_exists(&name).or_raise(|| StartSessionError::BranchFailed)?;
```

Older crates still hold some errors with `#[from]` or `#[source]`; they predate these rules. Don't add more.

### API design

- Use cases as functions on `Client`, not standalone structs
- Extension traits over static methods (`sessions.find_matches(query)`)
- Domain methods over leaking internals (`session.is_stale()`)
- CLI provides runtime context (cwd), core never reads environment

### Naming

- Error types: `<Domain>Error` (e.g., `GitError`, `RegistryError`)
- Operation types: `<Action><Domain>Opts`, `<Action><Domain>Output`
- Trait names: noun describing capability (e.g., `SessionMatch`, `SessionStore`)
- Domain predicates: `is_stale()`, `is_valid()` (not `check_stale()`)

### Testing

- Unit tests in `#[cfg(test)] mod tests` at bottom of source files
- Integration tests in `crates/komrade-machine/tests/` with shared helpers in `tests/common/mod.rs`
- `TestContext` implements `Context` with real git (`GitoxideBackend`) + `MockRegistry` + `MockPtyBackend`
- `TempRepo` creates a real temporary git repo with initial commit (required for worktree tests)
- `TestClientBuilder` (via `repo.client().build()`) wires up `Client<TestContext>` with sensible defaults
- For unit tests in komrade-tmux: `MockWindow`, `MockWindows` with call recording via `MockCall` enum

### Documentation style

One sentence per line in docs and markdown.
