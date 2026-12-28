# `komrade session pick`

A terminal UI to switch to a session or worktree, or to start a new session, without leaving tmux.
Run it from a popup bound to a tmux key, or directly in a shell.

```sh
komrade session pick
```

![The picker listing sessions and worktrees grouped by repository](images/session-pick-list.gif)

It lists what the daemon knows, so it needs a running one: without it, it says so.

## What it shows

Every komrade session and every worktree of this machine, under its project, one of the fleet or one in `[projects]` of the config, by its path below that.
What is in none is grouped by its parent directory.
The group of the worktree you started from comes first, and the tmux sessions that komrade did not start come last, with a preview of their screen.
What you opened last is listed once more on top.

Each entry shows its directory, its branch, its pull request, the size of its build directories and its state.

| State | Meaning |
| --- | --- |
| `● live` | Its tmux session is running. Enter switches to it. |
| `○ down` | A komrade session whose tmux session is gone. Enter restarts it. |
| `stale` | A komrade session whose worktree no longer exists. |
| `unreachable` | A komrade session whose directory cannot be reached, such as one on a disk that is not mounted. |
| `unknown` | tmux does not say whether it runs. |
| `worktree` | A worktree without a komrade session. Enter opens a shell in it. |

In front of the state of a session is a sign of what its agent does, as in `? ● live`.
A session has none when komrade does not know what runs in it, or whether it runs.

| Sign | Its agent |
| --- | --- |
| `◐` | Works. |
| `?` | Asked you a question, and waits for you. |
| `!` | Is blocked on a permission or a login. |
| `✗` | Failed, and you did not look since. |
| `✓` | Is done, and you did not look since. |
| `·` | Is idle. |

## Keys

| Key | Action |
| --- | --- |
| `j` / `k`, arrows | Move |
| `g` / `G` | First and last entry |
| `enter` | Open the entry; on a group header, start a session in it |
| `i`, `n` | Start a new session in the highlighted entry's group |
| `/` | Filter by words in any order; `enter` keeps the filter, `esc` clears it |
| `space` | Mark the entry, or the whole group on its header |
| `M` | Mark every entry whose pull request is merged |
| `x` | Clean the build directories |
| `d` | Delete a session with the worktree made for it, or a worktree, when no work is lost |
| `D` | The same when work is lost, and a whole clone once you type its name |
| `q`, `esc` | Quit |

`x`, `d` and `D` ask first, and work on the marked entries when there are any.
A workspace stays: `d` on its session ends the session alone, and `komrade workspace rm` removes the workspace.
Before `d` deletes what `M` marked, the forge is asked once more whether it is merged.

## Starting a session

`i` opens a dialog for the description.
The session is created next to the worktree you launched from when it is in that group, otherwise next to the group's `main` worktree, or any other worktree in it.
The description becomes the branch name and the worktree directory, exactly as with `komrade session start`.
Inside tmux the client switches to the new session; outside tmux the terminal attaches to it.

![The new session dialog](images/session-pick-dialog.gif)

## Filtering

`/` filters as you type.
Groups stay visible while one of their entries matches.

![Filtering on "auth"](images/session-pick-search.gif)

## tmux binding

```tmux
bind-key k display-popup -E -d "#{pane_current_path}" -w 90% -h 90% "komrade session pick"
```

The popup starts in the pane's directory, so the picker knows which repository you are in.
