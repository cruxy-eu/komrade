# Komrade

Git worktree manager with smart branch naming and tmux integration.

## Installation

```bash
cargo install --path komrade

# macOS: komrade HQ, the desktop app, which `komrade hq` opens
cargo install --path komrade_hq
```

A release has an archive for each system, with `komrade` in it, and `komrade_hq` and `komrade-menubar` in the two for macOS.
Put them in one directory on your `PATH`: `komrade hq` opens the `komrade_hq` next to it, and `komrade menubar install` starts the `komrade-menubar` next to it at login.
The binaries are not signed or notarised by Apple, so macOS refuses them when a browser downloaded the archive.
`xattr -d com.apple.quarantine komrade komrade_hq komrade-menubar` lets them run.

After an update, run `komrade daemon install` again, with the options that you gave it before: until then the old daemon goes on.
Your terminals and the agents in them go on meanwhile.

komrade needs `git` and `tmux`, and `gh` for pull requests, signed in with `gh auth login`.

## The first project

```bash
# The daemon, as a service: most commands need it
komrade daemon install

# A project belongs to a factory. Its directory is one around your clones, and no clone itself
komrade factory add acme
komrade project add gadgets --dir ~/git/gadgets --repo github.com/acme/gadgets

# A workspace in it, with Claude in its terminal
komrade start gadgets fix the login --agent claude
```

## Usage

```bash
# Start a workspace in the project of the directory you are in: a branch, a
# worktree for each repository, and a tmux session (needs a running daemon).
# Short for `komrade workspace start`
komrade start fixing api login-bug

# In a folder of another project, from an issue or a pull request
komrade start platform/0.19 '#88'

# Start a session: a worktree with smart branch naming plus a tmux session
komrade session start fixing api login-bug
# Creates: ../fix-api-login-bug (worktree)
# Branch:  fix/api/login-bug
# tmux:    session "fix-api-login-bug", running in the background (see it in C-b s)

# Switch to it right away
komrade session start --switch fixing api login-bug

# Override branch name
komrade session start --branch feature/my-branch some description

# In a directory that is in no repository: a tmux session there, no worktree
# (this, and the commands below about sessions, need a running daemon)
komrade session start --switch

# In a workspace that is there already: another session, no worktree
komrade session start login-bug --name claude

# Switch to a session (attaches when outside tmux)
komrade session open login-bug

# Pick a session or worktree to open, or start one, from a terminal UI
# (`komrade pick` for short)
komrade session pick

# Show a workspace, or go to the session of it that was started last
komrade workspace show login-bug
komrade workspace open login-bug

# Change the title it is listed with; its name stays
komrade workspace rename login-bug --title "Log in with a passkey"

# Rename a session, print what is on its screen, or end it and keep its worktree
komrade session rename terminal@login-bug claude
komrade session read claude@login-bug --lines 20
komrade session end claude@login-bug

# Run the daemon as a service that starts at login (launchd on macOS, a
# systemd user unit on Linux). The picker, HQ and most commands need it.
# On Linux it ends after your last logout, with the terminals that it opened,
# unless lingering is on: loginctl enable-linger
komrade daemon install

# Stop the service and remove it
komrade daemon uninstall

# macOS: open komrade HQ, the desktop app (needs `komrade_hq` next to `komrade`)
komrade hq

# macOS: show in the menu bar whether the daemon is active, idle or not
# running, and how many agents wait for you, from login on (needs
# `komrade-menubar` next to `komrade`: from the archive of a release, or with
# `cargo install --path komrade_menubar --force`).
# Its menu starts polling (everything is kept current with nothing open,
# until idle_after) and stops it (until HQ or the picker is opened), and
# disables or enables polling GitHub: disabled, GitHub is asked nothing
# and HQ and the picker show what it last said.
komrade menubar install

# Remove the menu bar item
komrade menubar uninstall

# Let this machine reach another one. On the one to reach, print a ticket
# (it pairs once, within 10 minutes):
komrade machine pair

# On this machine, add it and give it a name. This machine then reaches
# it; it does not reach this machine, unless it adds this machine too:
komrade machine add devbox <ticket>

# The machines this one reaches and whether each answers, and the ones
# that may connect here
komrade machine list

# Forget a machine (one this machine added keeps letting it in until this
# machine is removed there too)
komrade machine rm devbox

# Remove stale session entries (worktrees that no longer exist)
komrade session prune

# Preview what would be pruned without removing
komrade session prune --dry-run

# Make a worktree a workspace of its project, and list the workspaces
komrade workspace adopt
komrade workspace list

# Only those of one factory, or the sessions of one workspace
komrade workspace list --factory acme
komrade session list login-bug

# Only those with an agent that waits for you, is blocked, or failed
komrade workspace list --needs-me

# Remove the workspace you are in, or archive it and keep its record. It asks
# before work is lost, and the branches stay
komrade workspace rm .
komrade workspace archive .

# View current configuration and config file locations
komrade config view
```

## Configuration

Komrade loads configuration from:
1. `~/.config/komrade/config.toml` (user defaults)
2. `.komrade.toml` (repo-specific, takes precedence)

### Example Config

```toml
[branch]
# Valid component names for your project
components = ["api", "ui", "core", "operator", "console"]

# Default branch type when none specified
default_type = "feat"

[worktree]
# Default directory for new worktrees (relative to config file location)
default_target = ".."

# Rules for placing worktrees based on branch patterns
[[worktree.rules]]
pattern = "release/*"
target = "~/worktrees/releases"

[[worktree.rules]]
pattern = "feat/**"
target = "./features"

# Copy files from source worktree to new worktrees
[worktree.copy]
include = [".envrc", ".env.local", "config/**"]
exclude = ["**/secrets.json", "**/*.key"]

[terminal]
# Command to bring your terminal emulator to the foreground
# (e.g. when opening a session from HQ). macOS example:
focus = "open -a Alacritty"

[daemon]
# How long after HQ or the picker was last open, or polling was started, the
# daemon goes idle: it stops watching the worktrees and asking GitHub.
# User config only. Default: 15m
idle_after = "15m"

# The relay other machines find this one through.
# Machines that pair should use the same one.
# Without one the daemon stays local: it connects to no machine and none connects to it.
# User config only. Default: none
relay_url = "https://relay.example.com"

# Where `komrade project add` makes the directory of a project without --dir.
# User config only. Default: `projects` in komrade's data directory
workspaces_root = "~/komrade"

[picker]
# How many of the sessions, worktrees and tmux sessions opened last
# `komrade session pick` lists on top. 0 lists none.
# User config only. Default: 5
recent = 5

[review]
# The most open pull requests the daemon reads of one forge for review:
# the ones you opened and the ones that ask for your review.
# User config only. Default: 200
pull_request_limit = 200
# Of how many unread changes the daemon fetches the pushed commits before you
# open them, the ones that changed last. 0 fetches none ahead.
# User config only. Default: 10
fetch_ahead = 10

[journal]
# How many entries of what happened the daemon holds for `komrade journal`,
# from 1 to 20000.
# User config only. Default: 2000
tail = 2000
# For how many days and up to how many entries the journal is kept: an entry
# goes when either says so.
# User config only. Default: 90 and 100000
keep_days = 90
keep_entries = 100000
```

### Glob Pattern Syntax

Komrade uses glob patterns for branch rules and file copying:

| Pattern | Description | Example |
|---------|-------------|---------|
| `*` | Matches any characters except `/` | `feat/*` matches `feat/login` but not `feat/auth/oauth` |
| `**` | Matches any characters including `/` | `feat/**` matches `feat/login` and `feat/auth/oauth` |
| `?` | Matches any single character except `/` | `v?` matches `v1`, `v2` but not `v10` |
| `[abc]` | Matches any character in brackets | `[fb]oo` matches `foo` and `boo` |

### Worktree Configuration

| Option | Description | Default |
|--------|-------------|---------|
| `default_target` | Directory for new worktrees | `..` (parent of repo) |
| `rules` | Branch pattern → target directory mappings | `[]` |
| `copy.include` | Glob patterns for files to copy | `[]` |
| `copy.exclude` | Glob patterns to exclude from copying | `[]` |

**Target paths** can be:
- Absolute: `/home/user/worktrees`
- Home-relative: `~/worktrees`
- Config-relative: `./worktrees` or `../worktrees`

### Branch Type Keywords

Komrade recognizes these keywords in your description:

| Keyword | Branch Type |
|---------|-------------|
| `fix`, `fixing`, `bugfix` | `fix/` |
| `feat`, `feature`, `adding` | `feat/` |
| `chore` | `chore/` |
| `docs` | `docs/` |
| `refactor`, `refactoring` | `refactor/` |
| `test`, `testing` | `test/` |
| `style` | `style/` |
| `perf` | `perf/` |
| `ci` | `ci/` |
| `build` | `build/` |

### Examples

```bash
komrade session start fixing api login-bug
# → fix/api/login-bug

komrade session start adding console dark-mode
# → feat/console/dark-mode

komrade session start refactoring core database layer
# → refactor/core/database-layer

komrade session start foo-bar
# → feat/foo-bar (default type, no component)
```

## License

komrade is licensed under either of the [Apache License, Version 2.0](LICENSE-APACHE) or the [MIT license](LICENSE-MIT), at your option.
Unless you explicitly state otherwise, any contribution you intentionally submit for inclusion in komrade, as defined in the Apache-2.0 license, is dual licensed as above, without any additional terms or conditions.
