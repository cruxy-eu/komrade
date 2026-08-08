# Komrade

Git worktree manager with smart branch naming and tmux integration.

## Installation

```bash
cargo install --path komrade-cli
```

## Usage

```bash
# Start a new worktree with smart branch naming
komrade start fixing api login-bug
# Creates: ../fix-api-login-bug (worktree)
# Branch:  fix/api/login-bug
# Opens:   tmux window (if inside tmux)

# Override branch name
komrade start --branch feature/my-branch some description

# Skip tmux window creation
komrade start --no-tmux adding new feature

# Jump to a session's worktree directory (see "Shell Integration" below)
kcd login-bug

# Remove stale session entries (worktrees that no longer exist)
komrade prune

# Preview what would be pruned without removing
komrade prune --dry-run

# View current configuration and config file locations
komrade config view
```

## Shell Integration

`komrade cd <query>` selects the first session matching the query and prints its
worktree directory to stdout.
A child process cannot change its parent shell's working directory, so it only
prints the path — wrap it in a shell function to actually change directory.

The query matches the same way as `komrade open`: by session id, id prefix,
directory name, branch, or prompt words.

Add one of the following to your shell config:

```bash
# bash / zsh (~/.bashrc, ~/.zshrc)
kcd() { cd "$(komrade cd "$@")"; }
```

```fish
# fish (~/.config/fish/functions/kcd.fish)
function kcd
    cd (komrade cd $argv)
end
```

Then:

```bash
kcd login-bug     # cd into the first session matching "login-bug"
kcd fix api       # multi-word queries narrow the match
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

[tmux]
# Commands to run when a new tmux window is created
# {worktree_path} is replaced with the actual path
on_create = ["nvim ."]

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
# (e.g. when opening a session from the console). macOS example:
focus = "open -a Alacritty"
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
komrade start fixing api login-bug
# → fix/api/login-bug

komrade start adding console dark-mode
# → feat/console/dark-mode

komrade start refactoring core database layer
# → refactor/core/database-layer

komrade start foo-bar
# → feat/foo-bar (default type, no component)
```

## License

Apache-2.0
