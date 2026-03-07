# Tmux PTY Backend Design

## Summary

Add `TmuxPtyBackend<C: Context>` in komrade-tmux that implements `PtyBackend`, as an alternative to `DtachBackend`.
Users select their preferred backend via config.

## Motivation

- **Redundant layering**: inside tmux, komrade creates a tmux window and runs `dtach -a` inside it — two multiplexers doing the same thing.
- **Scrollback**: tmux keeps a scrollback buffer. With dtach, output before attach is lost. With tmux, you can spawn in the background, open later, and scroll up to see everything.
- **Fewer dependencies**: users with tmux don't need dtach installed separately.

## Design

### New types in komrade-tmux

`komrade-tmux/src/pty/mod.rs`:

- `TmuxPtyBackend<C: Context>` — implements `PtyBackend`, associated type `Pty = TmuxPty`.
- `TmuxPty` — implements `Pty`.

Uses `-S <socket>` flag on all tmux commands to create isolated per-session tmux servers.
Reuses the existing `Context`/`Backend` abstraction for testability (same pattern as `TmuxWindows`).

### Trait mapping

| `PtyBackend` / `Pty` | tmux command |
|---|---|
| `spawn(cmd, socket, cwd)` | `tmux -S <socket> new-session -d -c <cwd> <cmd>` |
| `connect(socket)` | `tmux -S <socket> has-session` + return handle |
| `attach()` | `tmux -S <socket> attach-session` (blocks) |
| `attach_cmd(target)` | `"tmux -S <socket> move-window -t {target}"` |
| `is_alive()` | `tmux -S <socket> has-session` |
| `kill()` | `tmux -S <socket> kill-session` |

### `attach_cmd` signature change

`Pty::attach_cmd` gains a `target` parameter:

```rust
fn attach_cmd(&self, target: &str) -> String;
```

- `DtachPty`: ignores target, returns `"dtach -a <socket>"`.
- `TmuxPty`: returns `"tmux -S <socket> move-window -t {target}"`.

`WindowPtyExt` passes the window ID as target.

### New tmux client operations

The tmux `Client` gets new session commands: `new-session`, `has-session`, `kill-session`, `attach-session`.
All support `-S <socket>` for per-session socket files.

### Config

```toml
[pty]
backend = "tmux"  # or "dtach" (default)
scrollback = 5000  # optional, tmux default if omitted
```

Scrollback is passed to the tmux session via `set-option history-limit`.

### Context wiring

Separate context types — the CLI constructs the right context based on config.
No changes to the `Context` trait itself.

### Testing

Testable via existing `MockBackend`/`MockContext` pattern in komrade-tmux.

### Crate placement

All new code lives in komrade-tmux.
No new crates.
