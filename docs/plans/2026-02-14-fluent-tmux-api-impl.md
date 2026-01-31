# Fluent tmux API Implementation Plan

> **For Claude:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task.

**Goal:** Port all tmux commands in `komrade-tmux` to a fluent builder API following the existing `ListWindows` pattern.

**Architecture:** Each tmux command is a struct implementing `Args + HasBackend<B> + Cmd<B>`, getting `Execute` via blanket impl. `Client<B>` exposes factory methods returning builders. See `docs/plans/2026-02-14-fluent-tmux-api-design.md` for full design.

**Tech Stack:** Rust, `std::process::Command`, `thiserror`

---

### Task 1: Fix compilation — clean up trait hierarchy and ListWindows

The crate currently has 15 compile errors. Fix them to establish a clean baseline before adding new commands.

**Files:**
- Modify: `komrade-tmux/src/client/cmd/mod.rs` — fix `Cmd` trait (remove `HasBackend` supertrait merge, keep separate)
- Modify: `komrade-tmux/src/client/cmd/list_windows.rs` — implement `HasBackend` separately, rename methods to short names
- Modify: `komrade-tmux/src/client/mod.rs` — remove unused imports, fix tests, remove `Backend` impl for `&B` if causing conflicts
- Modify: `komrade-tmux/src/window/mod.rs` — comment out or stub uncompilable code in `TmuxWindows` / `TmuxWindow` (uses old API)
- Modify: `komrade-tmux/src/client/backend/real.rs` — comment out or stub uncompilable code referencing old `Backend` trait
- Modify: `komrade-tmux/src/client/backend/mod.rs` — fix imports
- Modify: `komrade-tmux/src/prelude.rs` — fix exports to match new module structure
- Modify: `komrade-tmux/src/lib.rs` — fix re-exports

**Step 1: Make internal traits `pub(crate)` in `cmd/mod.rs`**

Only `Execute` should be public. All other traits are implementation details:

```rust
pub(crate) trait Args: Send + Sync {
    fn apply<C: CmdBuilder>(&self, builder: &mut C);
}

pub(crate) trait Cmd<B: Backend>: Args + HasBackend<B> {
    type Output;
    fn handle(output: CmdProcess) -> Result<Self::Output, TmuxError>;
}

pub(crate) trait CmdBuilder: Sized { ... }
pub(crate) trait HasBackend<B: Backend> { ... }

// Only this is public — the user-facing API
pub trait Execute {
    type Output;
    fn execute(&self) -> Result<Self::Output, TmuxError>;
}
```

Also make `Backend` trait `pub(crate)` in `client/mod.rs` — users create `Client::raw()` and never reference `Backend` directly.

**Step 2: Fix `ListWindows` — implement `HasBackend` separately**

The issue is `ListWindows` implements `backend()` directly on `Cmd` instead of on `HasBackend`. Fix `list_windows.rs`:

```rust
impl<'b, B: Backend> HasBackend<B> for ListWindows<'b, B> {
    fn backend(&self) -> &B {
        &self.backend
    }
}

impl<'b, B: Backend> Cmd<B> for ListWindows<'b, B> {
    type Output = ListWindowsOutput;

    fn handle(mut process: CmdProcess) -> Result<ListWindowsOutput, TmuxError> {
        // ... existing handle code ...
    }
}
```

Rename builder methods to short names:
- `with_format()` -> `format()`
- `with_target_window()` -> `target()`
- `with_all()` -> `all()`

And change signatures from `with_all(mut self, all: bool)` to `all(mut self)` (no-arg boolean setter).

**Step 3: Fix `client/mod.rs`**

- Remove `use std::io::Read;` (unused)
- Remove `use std::process::Command;` (unused)
- Make `Backend` trait `pub(crate)` — users only see `Client` and `Execute`
- Remove `Backend for &B` impl if it causes E0119 conflicts
- Fix test module: the test uses undefined `args` variable and `CommandBuilder` API that doesn't exist yet. Comment out or fix tests.

**Step 4: Stub out broken code in `window/mod.rs`**

The `TmuxWindows` impl references methods (`create_window`, `find`) that don't exist on the new `Client`. Comment out the impl bodies with `todo!()` or remove — these will be ported in a later task.

Similarly `WindowId::new` returns wrong type, `WindowId::validate` returns wrong type. Fix these.

**Step 5: Stub out broken code in `client/backend/real.rs` and `client/backend/mod.rs`**

These reference old `Backend` trait, `TmuxWindows`, `MockTmuxBackend`. Comment out what doesn't compile; we'll port this code in later tasks.

**Step 6: Fix `prelude.rs` and `lib.rs` exports**

Make sure re-exports match the actual module structure. Remove references to types that no longer exist at those paths.

**Step 7: Run `cargo check -p komrade-tmux` and verify 0 errors**

Run: `cargo check -p komrade-tmux 2>&1`
Expected: Compiles with at most warnings, no errors.

**Step 8: Commit**

```bash
git add komrade-tmux/
git commit -m "fix: get komrade-tmux compiling with new trait hierarchy"
```

---

### Task 2: Add mock backend for testing

Create a mock backend that captures args instead of spawning tmux, so all command structs can be tested without tmux.

**Files:**
- Create: `komrade-tmux/src/client/cmd/test_helpers.rs`
- Modify: `komrade-tmux/src/client/cmd/mod.rs` — add `mod test_helpers`

**Step 1: Write the mock backend**

```rust
// test_helpers.rs
#[cfg(test)]
use super::*;
#[cfg(test)]
use std::sync::Mutex;

#[cfg(test)]
pub struct MockBackend {
    pub captured_args: Mutex<Vec<Vec<String>>>,
    pub stdout_response: Mutex<String>,
}

#[cfg(test)]
impl MockBackend {
    pub fn new() -> Self {
        Self {
            captured_args: Mutex::new(Vec::new()),
            stdout_response: Mutex::new(String::new()),
        }
    }

    pub fn with_stdout(self, response: &str) -> Self {
        *self.stdout_response.lock().unwrap() = response.to_string();
        self
    }

    pub fn last_args(&self) -> Vec<String> {
        self.captured_args.lock().unwrap().last().cloned().unwrap_or_default()
    }
}

#[cfg(test)]
impl Backend for MockBackend {
    fn call<A: Args>(&self, args: &A) -> Result<CmdProcess, TmuxError> {
        let mut builder = ArgCapture::new();
        args.apply(&mut builder);
        self.captured_args.lock().unwrap().push(builder.args);

        let response = self.stdout_response.lock().unwrap().clone();
        Ok(CmdProcess {
            stdout: Box::new(std::io::Cursor::new(response.into_bytes())),
            stderr: Box::new(std::io::Cursor::new(Vec::new())),
            child: None,
        })
    }
}

#[cfg(test)]
pub struct ArgCapture {
    pub args: Vec<String>,
}

#[cfg(test)]
impl ArgCapture {
    pub fn new() -> Self {
        Self { args: Vec::new() }
    }
}

#[cfg(test)]
impl CmdBuilder for ArgCapture {
    fn arg(&mut self, value: &str) -> &mut Self {
        self.args.push(value.to_string());
        self
    }
}
```

**Step 2: Write tests for ListWindows using MockBackend**

All tests go through `execute()` — testing the full pipeline (arg building + output parsing). Use `backend.last_args()` to verify the correct CLI args were built.

Add to `list_windows.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::cmd::test_helpers::MockBackend;

    #[test]
    fn test_list_windows_default() {
        let backend = MockBackend::new().with_stdout("window1\nwindow2\n");
        let output = ListWindows::new(&backend).execute().unwrap();
        assert_eq!(output.lines, vec!["window1", "window2"]);
        assert_eq!(backend.last_args(), vec!["list-windows"]);
    }

    #[test]
    fn test_list_windows_all() {
        let backend = MockBackend::new().with_stdout("");
        let _ = ListWindows::new(&backend).all().execute().unwrap();
        assert_eq!(backend.last_args(), vec!["list-windows", "-a"]);
    }

    #[test]
    fn test_list_windows_with_format_and_target() {
        let backend = MockBackend::new().with_stdout("");
        let id = WindowId::new("@1").unwrap();
        let _ = ListWindows::new(&backend)
            .format("#{window_id}")
            .target(id)
            .execute()
            .unwrap();
        assert_eq!(backend.last_args(), vec!["list-windows", "-F", "#{window_id}", "-t", "@1"]);
    }

    #[test]
    fn test_list_windows_empty_output() {
        let backend = MockBackend::new().with_stdout("");
        let output = ListWindows::new(&backend).execute().unwrap();
        assert!(output.lines.is_empty());
    }
}
```

**Step 3: Run tests**

Run: `cargo test -p komrade-tmux 2>&1`
Expected: All tests pass.

**Step 4: Commit**

```bash
git add komrade-tmux/
git commit -m "test: add mock backend and ListWindows tests"
```

---

### Task 3: Implement `KillWindow`

**Files:**
- Create: `komrade-tmux/src/client/cmd/kill_window.rs`
- Modify: `komrade-tmux/src/client/cmd/mod.rs` — add `mod kill_window; pub use kill_window::KillWindow;`
- Modify: `komrade-tmux/src/client/mod.rs` — add to `Operations` trait and `Client` impl

**Step 1: Write failing tests in `kill_window.rs`**

All tests go through `execute()`, verify args via `backend.last_args()`.

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::cmd::test_helpers::MockBackend;

    #[test]
    fn test_kill_window_target() {
        let backend = MockBackend::new().with_stdout("");
        let id = WindowId::new("@1").unwrap();
        KillWindow::new(&backend).target(id).execute().unwrap();
        assert_eq!(backend.last_args(), vec!["kill-window", "-t", "@1"]);
    }

    #[test]
    fn test_kill_window_all() {
        let backend = MockBackend::new().with_stdout("");
        let id = WindowId::new("@1").unwrap();
        KillWindow::new(&backend).target(id).all().execute().unwrap();
        assert_eq!(backend.last_args(), vec!["kill-window", "-a", "-t", "@1"]);
    }
}
```

**Step 2: Run tests to verify they fail**

Run: `cargo test -p komrade-tmux kill_window 2>&1`
Expected: FAIL — module doesn't exist yet.

**Step 3: Implement `KillWindow`**

```rust
use crate::client::cmd::*;

/// kill-window [-a] [-t target-window]
pub struct KillWindow<'b, B: Backend> {
    backend: &'b B,
    target: Option<WindowId>,
    all: bool,
}

impl<'b, B: Backend> KillWindow<'b, B> {
    pub fn new(backend: &'b B) -> Self {
        Self { backend, target: None, all: false }
    }

    pub fn target(mut self, id: WindowId) -> Self {
        self.target = Some(id);
        self
    }

    pub fn all(mut self) -> Self {
        self.all = true;
        self
    }
}

impl<B: Backend> HasBackend<B> for KillWindow<'_, B> {
    fn backend(&self) -> &B { self.backend }
}

impl<B: Backend> Args for KillWindow<'_, B> {
    fn apply<C: CmdBuilder>(&self, builder: &mut C) {
        builder.arg("kill-window");
        if self.all { builder.arg("-a"); }
        if let Some(t) = &self.target { builder.arg("-t").arg(&t.to_string()); }
    }
}

impl<B: Backend> Cmd<B> for KillWindow<'_, B> {
    type Output = ();
    fn handle(_process: CmdProcess) -> Result<(), TmuxError> {
        // kill-window has no meaningful stdout
        Ok(())
    }
}
```

**Step 4: Add to `cmd/mod.rs` and `Operations` trait**

In `cmd/mod.rs`:
```rust
mod kill_window;
pub use kill_window::KillWindow;
```

In `client/mod.rs` `Operations` trait:
```rust
fn kill_window(&self) -> KillWindow<B>;
```

In `Client<B>` impl:
```rust
fn kill_window(&self) -> KillWindow<B> {
    KillWindow::new(&self.backend)
}
```

**Step 5: Run tests**

Run: `cargo test -p komrade-tmux kill_window 2>&1`
Expected: PASS

**Step 6: Commit**

```bash
git add komrade-tmux/
git commit -m "feat: add KillWindow command"
```

---

### Task 4: Implement `SelectWindow`

Same pattern as Task 3.

**Files:**
- Create: `komrade-tmux/src/client/cmd/select_window.rs`
- Modify: `komrade-tmux/src/client/cmd/mod.rs`
- Modify: `komrade-tmux/src/client/mod.rs`

**Struct fields:** `target: Option<WindowId>`, `last: bool`, `next: bool`, `previous: bool`

**Args:** `select-window`, `-l` if last, `-n` if next, `-p` if previous, `-t <id>` if target.

**Output:** `()`

**Tests:** All tests go through `execute()`, verify args via `backend.last_args()`. Test each flag combination.

Follow exact same TDD steps as Task 3.

**Commit:** `feat: add SelectWindow command`

---

### Task 5: Implement `NewWindow`

**Files:**
- Create: `komrade-tmux/src/client/cmd/new_window.rs`
- Modify: `komrade-tmux/src/client/cmd/mod.rs`
- Modify: `komrade-tmux/src/client/mod.rs`

**Struct fields:** `name: Option<String>`, `start_directory: Option<String>`, `target: Option<WindowId>`, `format: Option<String>`, `detached: bool`, `print: bool`

**Args:** `new-window`, `-d` if detached, `-P` if print, `-n <name>`, `-c <dir>`, `-t <id>`, `-F <fmt>`

**Output:** `NewWindowOutput { id: Option<String> }` — parsed from stdout when `-P -F "#{window_id}"` is used.

**Handle:** Read first line from stdout, trim it.

**Tests:** verify args, verify stdout parsing.

**Commit:** `feat: add NewWindow command`

---

### Task 6: Implement `RenameWindow`

**Files:**
- Create: `komrade-tmux/src/client/cmd/rename_window.rs`
- Modify: `komrade-tmux/src/client/cmd/mod.rs`
- Modify: `komrade-tmux/src/client/mod.rs`

**Struct fields:** `target: Option<WindowId>`, `name: String`

Note: `name` is a required positional arg for `rename-window`. The builder should require it. Use `name: Option<String>` and error in `handle()` if not set, OR accept it in constructor. Recommend: `client.rename_window("new-name").target(id).execute()`.

Actually, for consistency with tmux: `rename-window [-t target-window] new-name`. Make `name` a required param in the `Client` factory method:

```rust
fn rename_window(&self, new_name: &str) -> RenameWindow<B>;
```

**Args:** `rename-window`, `-t <id>` if target, then `<name>` positional.

**Output:** `()`

**Tests:** verify args.

**Commit:** `feat: add RenameWindow command`

---

### Task 7: Implement `SendKeys`

**Files:**
- Create: `komrade-tmux/src/client/cmd/send_keys.rs`
- Modify: `komrade-tmux/src/client/cmd/mod.rs`
- Modify: `komrade-tmux/src/client/mod.rs`

**Struct fields:** `target: Option<String>` (pane, not WindowId), `keys: Vec<String>`, `literal: bool`, `hex: bool`, `repeat_count: Option<u32>`

**Args:** `send-keys`, `-l` if literal, `-H` if hex, `-N <count>`, `-t <target>`, then keys as positional args.

**Output:** `()`

**Tests:** verify args for various combinations.

**Commit:** `feat: add SendKeys command`

---

### Task 8: Implement `SplitWindow`

**Files:**
- Create: `komrade-tmux/src/client/cmd/split_window.rs`
- Modify: `komrade-tmux/src/client/cmd/mod.rs`
- Modify: `komrade-tmux/src/client/mod.rs`

**Struct fields:** `target: Option<String>`, `horizontal: bool`, `vertical: bool`, `start_directory: Option<String>`, `size: Option<String>`, `full: bool`, `before: bool`, `detached: bool`, `format: Option<String>`, `print: bool`

**Args:** `split-window`, `-h` if horizontal, `-v` if vertical, `-f` if full, `-b` if before, `-d` if detached, `-P` if print, `-c <dir>`, `-l <size>`, `-t <target>`, `-F <fmt>`

**Output:** `SplitWindowOutput { pane_id: Option<String> }` — parsed from stdout when `-P -F "#{pane_id}"` is used.

**Tests:** verify args, verify stdout parsing.

**Commit:** `feat: add SplitWindow command`

---

### Task 9: Implement `SetOption`

**Files:**
- Create: `komrade-tmux/src/client/cmd/set_option.rs`
- Modify: `komrade-tmux/src/client/cmd/mod.rs`
- Modify: `komrade-tmux/src/client/mod.rs`

**Struct fields:** `target: Option<String>`, `option: String`, `value: Option<String>`, `global: bool`, `window: bool`, `append: bool`, `unset: bool`

Factory: `client.set_option("option-name")` — option name is required.

**Args:** `set-option`, `-g` if global, `-w` if window, `-a` if append, `-u` if unset, `-t <target>`, then `<option>` `<value>` positional.

**Output:** `()`

**Tests:** verify args.

**Commit:** `feat: add SetOption command`

---

### Task 10: Implement `ShowOptions`

**Files:**
- Create: `komrade-tmux/src/client/cmd/show_options.rs`
- Modify: `komrade-tmux/src/client/cmd/mod.rs`
- Modify: `komrade-tmux/src/client/mod.rs`

**Struct fields:** `target: Option<String>`, `option: Option<String>`, `global: bool`, `window: bool`, `value_only: bool`

**Args:** `show-options`, `-g` if global, `-w` if window, `-v` if value_only, `-t <target>`, then `<option>` if set.

**Output:** `ShowOptionsOutput { values: Vec<String> }` — lines from stdout. When querying a single option with `-v`, first line is the value.

**Handle:** Read all lines from stdout.

**Tests:** verify args, verify parsing.

**Commit:** `feat: add ShowOptions command`

---

### Task 11: Implement `FindWindow`

**Files:**
- Create: `komrade-tmux/src/client/cmd/find_window.rs`
- Modify: `komrade-tmux/src/client/cmd/mod.rs`
- Modify: `komrade-tmux/src/client/mod.rs`

**Struct fields:** `target: Option<String>`, `match_string: String`, `regex: bool`, `content: bool`, `name_only: bool`, `ignore_case: bool`

Factory: `client.find_window("match-string")` — match string is required.

**Args:** `find-window`, `-r` if regex, `-C` if content, `-N` if name_only, `-i` if ignore_case, `-t <target>`, then `<match_string>` positional.

**Output:** `FindWindowOutput { lines: Vec<String> }`

**Tests:** verify args.

**Commit:** `feat: add FindWindow command`

---

### Task 12: Clean up legacy code

Once all commands are implemented and tested, clean up the old code.

**Files:**
- Modify: `komrade-tmux/src/old.rs` — remove deprecated functions that are now covered by the fluent API
- Modify: `komrade-tmux/src/client/backend/real.rs` — remove old `Backend` trait impl methods that are now individual command structs
- Modify: `komrade-tmux/src/client/backend/mod.rs` — remove old `MockTmuxBackend` export
- Modify: `komrade-tmux/src/window/mod.rs` — update `TmuxWindows` to use new client API
- Modify: `komrade-tmux/src/prelude.rs` — update exports
- Modify: `komrade-tmux/src/lib.rs` — update re-exports

**Step 1: Update `TmuxWindows::list_windows()` to use new fluent API**

```rust
fn list_windows(&self) -> Result<Vec<Self::Window>, TmuxError> {
    let output = self.tmux
        .list_windows()
        .format("#{window_id}|#{window_name}".to_string())
        .execute()?;
    // parse output.lines into TmuxWindow instances
}
```

**Step 2: Remove deprecated free functions from `old.rs`**

Remove: `list_windows()`, `list_window_names()`, `get_window_option()`, `set_window_option()` and any other functions that are now commands.

Keep: layout-related functions (`load_layout`, `create_window_with_layout`, `apply_layout_panes`, etc.) — these use `split_window` and `send_keys` internally and can be ported in a follow-up.

**Step 3: Run full test suite**

Run: `cargo test -p komrade-tmux 2>&1`
Expected: All pass.

Run: `cargo check -p komrade-core 2>&1`
Expected: May have errors — note them for follow-up but don't block this task.

**Step 4: Commit**

```bash
git add komrade-tmux/
git commit -m "refactor: clean up legacy tmux code, use fluent API in TmuxWindows"
```

---

### Task 13: Fix `komrade-core` compilation

Update `komrade-core` to work with the new `komrade-tmux` API.

**Files:**
- Modify: `komrade-core/src/window.rs` — update `SessionWindows` to use new client
- Modify: `komrade-core/src/client_old.rs` — update old client references
- Modify: `komrade-core/src/prelude.rs` — update tmux re-exports
- Modify: `komrade-core/src/client/mod.rs` — update tmux references

**Step 1: Run `cargo check -p komrade-core` to identify all errors**

**Step 2: Fix each error, updating imports and API calls**

**Step 3: Run `cargo test` for full workspace**

Run: `cargo test 2>&1`
Expected: All pass.

**Step 4: Commit**

```bash
git add komrade-core/
git commit -m "refactor: update komrade-core to use new fluent tmux API"
```
