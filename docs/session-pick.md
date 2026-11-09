# `komrade session pick`

A terminal UI to switch to a session or worktree, or to start a new session, without leaving tmux.
Run it from a popup bound to a tmux key, or directly in a shell.

```sh
komrade session pick
```

![The picker listing sessions and worktrees grouped by repository](images/session-pick-list.gif)

## What it shows

Every komrade session plus every worktree of the repository you run it from, grouped by parent directory.
A group is a repository, or one release line of a repository laid out as `repo/<version>/<worktree>`.
The group of the worktree you started from comes first.

Each entry shows its directory, its branch and its state.

| State | Meaning |
| --- | --- |
| `● live` | Its tmux session is running. Enter switches to it. |
| `○ down` | A komrade session whose tmux session is gone. Enter restarts it. |
| `stale` | A komrade session whose worktree no longer exists. |
| `worktree` | A worktree without a komrade session. Enter starts a tmux session in it. |

## Keys

| Key | Action |
| --- | --- |
| `j` / `k`, arrows | Move |
| `g` / `G` | First and last entry |
| `enter` | Open the entry; on a group header, start a session in it |
| `i` | Start a new session in the highlighted entry's group |
| `/` | Filter by directory, branch or prompt; `enter` keeps the filter, `esc` clears it |
| `q`, `esc` | Quit |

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
