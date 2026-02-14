# Update komrade-core for new komrade-tmux API

## Problem

The komrade-tmux crate was refactored with a new context-based, generic API.
The old exports (`Tmux`, `TmuxBackend`, free functions like `create_window`,
`load_layout`, `generate_window_name`) no longer exist. komrade-core has 65
compilation errors.

## New komrade-tmux API

- `Windows` trait: `create_new`, `find_by_id`, `find_by_option`, `list_windows`
- `Window` trait: `id`, `name`, `select`, `rename`, `kill`, `send_keys`, `get_option`, `set_option`
- `TmuxWindows<C: Context>` / `TmuxWindow<C: Context>`: concrete implementations
- `Client<B: Backend>`: fluent command builders for raw tmux commands
- `Context` trait: provides backend access (`TmuxContext` for real, `MockContext` for tests)

## Design Decisions

1. **Drop `type Tmux` from core's Context trait.** Core doesn't need a tmux
   associated type. Tmux window management is handled through `SessionWindows`.

2. **`SessionWindows<W: Windows>` owns a generic `W`.** Provides session-aware
   window operations (find by session, create for session, find-or-create).
   Generic and owned for zero-cost abstraction and easy mocking in tests.

3. **Tmux remains optional.** Client operations receive `Option<SessionWindows<W>>`
   since komrade can work without tmux. Operations that need tmux fail gracefully.

4. **`client_old.rs` excluded from compilation** but kept in repo as reference.
   Will be deleted later.

## Files to Change

| File | Action |
|------|--------|
| `lib.rs` | Exclude `client_old` from compilation |
| `prelude.rs` | Replace `TmuxBackend` export with `Windows` trait |
| `client/mod.rs` | Remove `type Tmux` from Context, fix imports, fix DefaultContext |
| `window.rs` | Rewrite `SessionWindows` as `SessionWindows<W: Windows>` |
| `client/start.rs` | Use SessionWindows, fix `self` -> `ctx` |
| `client/open.rs` | Use SessionWindows, fix references |
| `client/prune.rs` | Use SessionWindows, fix `self` -> `context` |
| `client/remove.rs` | Use SessionWindows, fix `context` -> `ctx` |
| `client/list.rs` | Fix missing imports |

## Files Unchanged

- `session/` module (no tmux dependency)
- `config.rs` (re-exports `TmuxConfig`, still valid)
- `git/`, `worktree/` modules (unrelated)
