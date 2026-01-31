# Fluent tmux Command API

## Goal

Port all tmux commands in `komrade-tmux` to a fluent builder API:

```rust
client.list_windows().all().format("#{window_id}").execute()?;
client.kill_window().target(id).execute()?;
```

## Trait Architecture (existing)

```
Args           - builds CLI args via apply()
HasBackend<B>  - holds &B reference
Cmd<B>: Args + HasBackend<B>  - defines Output type + handle()
Execute        - blanket impl: calls backend.call(self) then Cmd::handle()
```

`Client<B>` exposes factory methods returning builder structs. Each builder implements all three traits, gaining `execute()` for free.

## Commands to Implement

### Already done

- `list-windows` -> `ListWindows` (`list_windows()`)

### New commands

Each gets a struct in `client/cmd/<name>.rs`:

| tmux command | Struct | Client method | Builder methods | Output |
|---|---|---|---|---|
| `kill-window` | `KillWindow` | `kill_window()` | `target()`, `all()` | `()` |
| `select-window` | `SelectWindow` | `select_window()` | `target()`, `last()`, `next()`, `previous()` | `()` |
| `new-window` | `NewWindow` | `new_window()` | `name()`, `start_directory()`, `target()`, `format()`, `detached()`, `kill()`, `print()`, `before()` | `NewWindowOutput { id: String }` |
| `rename-window` | `RenameWindow` | `rename_window()` | `target()`, `name()` | `()` |
| `send-keys` | `SendKeys` | `send_keys()` | `target()`, `keys()`, `literal()`, `hex()`, `repeat_count()` | `()` |
| `split-window` | `SplitWindow` | `split_window()` | `target()`, `horizontal()`, `vertical()`, `start_directory()`, `size()`, `full()`, `before()`, `detached()`, `format()`, `print()` | `SplitWindowOutput { pane_id: String }` |
| `set-option` | `SetOption` | `set_option()` | `target()`, `option()`, `value()`, `global()`, `window()`, `append()`, `unset()` | `()` |
| `show-options` | `ShowOptions` | `show_options()` | `target()`, `option()`, `global()`, `window()`, `value_only()` | `ShowOptionsOutput { value: Option<String> }` |
| `find-window` | `FindWindow` | `find_window()` | `target()`, `query()`, `regex()`, `content()`, `name_only()` | `FindWindowOutput { lines: Vec<String> }` |

## Builder Pattern

Each struct follows the same shape:

```rust
pub struct KillWindow<'b, B: Backend> {
    backend: &'b B,
    target: Option<WindowId>,
    all: bool,
}

impl<'b, B: Backend> KillWindow<'b, B> {
    pub fn new(backend: &'b B) -> Self { ... }
    pub fn target(mut self, id: WindowId) -> Self { self.target = Some(id); self }
    pub fn all(mut self) -> Self { self.all = true; self }
}
```

- Builder methods consume and return `self` (move semantics)
- Boolean flags default `false`, set to `true` via no-arg method
- Optional params take their value type directly
- Short method names matching tmux flag semantics (no `with_` prefix)

## File Structure

```
komrade-tmux/src/client/cmd/
  mod.rs              # traits: Args, Cmd, CmdBuilder, Execute, HasBackend
  list_windows.rs     # (existing)
  kill_window.rs
  select_window.rs
  new_window.rs
  rename_window.rs
  send_keys.rs
  split_window.rs
  set_option.rs
  show_options.rs
  find_window.rs
```

## Operations Trait Update

`Operations<B>` gets a factory method for each command:

```rust
pub trait Operations<B: Backend> {
    fn is_available(&self) -> bool;
    fn list_windows(&self) -> ListWindows<B>;
    fn kill_window(&self) -> KillWindow<B>;
    fn select_window(&self) -> SelectWindow<B>;
    fn new_window(&self) -> NewWindow<B>;
    fn rename_window(&self) -> RenameWindow<B>;
    fn send_keys(&self) -> SendKeys<B>;
    fn split_window(&self) -> SplitWindow<B>;
    fn set_option(&self) -> SetOption<B>;
    fn show_options(&self) -> ShowOptions<B>;
    fn find_window(&self) -> FindWindow<B>;
}
```

## Cleanup

- Update `ListWindows` to use short method names (`all()`, `format()`, `target()`)
- Remove legacy code from `old.rs` and `backend/real.rs` once all commands are ported
- Update `window/mod.rs` (`TmuxWindows`, `TmuxWindow`) to use new client API
- Update `komrade-core` consumers to use new API

## Design Decisions

- **One struct per command**: explicit, testable, no macro magic
- **Short method names**: `.target()` not `.with_target()` - matches tmux semantics
- **`()` for void commands**: kill, select, rename, send-keys return `Result<(), TmuxError>`
- **`HasBackend` separate trait**: kept for composability
- **Backend trait unchanged**: `fn call<A: Args>(&self, args: &A) -> Result<CmdProcess, TmuxError>`
- **Internal traits are `pub(crate)`**: `Args`, `CmdBuilder`, `HasBackend`, `Cmd`, `Backend` are all `pub(crate)`. Only `Execute` is `pub`. This means users can call `.target().execute()` but NOT `.apply()` — the internal plumbing is invisible outside the crate
