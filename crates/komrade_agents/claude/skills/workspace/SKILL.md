---
name: workspace
description: The komrade workspace that you work in, and its repositories. Use it when the work needs a repository of the project that is not in this workspace, before you clone one or make a worktree, and when you want to know your own address, workspace or project.
---

# Your workspace

`komrade whoami` prints your address, your workspace, your project and the name of the user.
When `komrade` is not there, or is an older one that does not know a command of this text, run `"$KOMRADE_BIN"` in its place: it is the komrade that started you.

## Add a repository

When the work needs another repository of your project, add it instead of cloning it.
Name your workspace as `whoami` prints it, here `kp/0.19/api`:

```bash
komrade workspace add-repo kp/0.19/api widgets
```

Its worktree comes next to the others, on the branch of your workspace. Nothing else moves.
It may take a while when the repository has to be cloned first.
When it is refused, the text says why. Tell the user, and do not make a clone or a worktree yourself.
