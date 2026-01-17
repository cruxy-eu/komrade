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
```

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
