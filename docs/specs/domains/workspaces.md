# Workspaces

A workspace is the core unit of komrade: one directory on one machine for one piece of work.
It is what the inbox lists, where most sessions live, and what an address is built on.
Every workspace belongs to one project, and every project to one factory.
No name of a workspace names a machine.

This document describes the district "Workspaces": factories, projects, repositories, workspaces, worktrees and their addresses.
Factories with projects are built, in [step P2](../plan.md#p2-a-factory-has-projects), without their Komrades and their board.
Where things run, and which machine keeps what, is in [the fleet](fleet.md).
Sessions, the agents in them and their status are a district of their own: [sessions](sessions.md).

## The model

```mermaid
erDiagram
  FACTORY ||--o{ PROJECT : "has"
  FACTORY ||--o{ KOMRADE : "employs"
  PROJECT ||--|{ REPOSITORY : "works on, by URL"
  PROJECT ||--o{ WORKSPACE : "names"
  WORKSPACE ||--|{ WORKTREE : "one per repository"
  WORKTREE }o--|| REPOSITORY : "checks out"
  WORKTREE ||--|{ BRANCH : "carries a stack of"
  WORKSPACE ||--|{ CHANGE : "one per branch and repository"
  WORKSPACE |o--o{ WORKSPACE : "parent of"
  WORKSPACE |o--o{ SESSION : "is the place of"
  WORKSPACE }o--|| MACHINE : "bound to, once"
```

| Concept | Example | Was |
|---|---|---|
| Factory | `acme` | A separate idea of a factory. |
| Project | `platform`, `komrade` | Directories in one machine's configuration, `[projects]`. |
| Repository | `github.com/cruxy-eu/komrade` | Unchanged. |
| Workspace | `komrade/fix-inbox` | Half of a session: its path and its branch. "Workspace" used to name the stores, now [the archive](reviewing.md#the-archive). |
| Worktree | `~/git/cruxy/komrade-fix-inbox` | Unchanged: git's. |
| Session | `claude@komrade/fix-inbox` | The other half of a session. It is the district [sessions](sessions.md). |

## Factory

A factory is what my projects and my [Komrades](komrades.md) belong to: it has the one, and employs the other.
Everything belongs to one factory.

```text
factory     acme
project       platform      the repositories gizmos and widgets
project       gadgets       one repository
project       notes         one repository
```

| Field | Meaning | Example |
|---|---|---|
| Name | What I call it. | `acme` |
| Aliases | Other names that find it. | `ac` |
| Projects | Its [projects](#project). | `platform`, `gadgets`, `notes` |
| Komrades | The [Komrades](komrades.md) that work in it. | `yuri` |
| Hub | The machine its state lives on, and the one writer of that state: see [hub](fleet.md#hub). | `minipc` |
| Board worker | Who works its [board](orchestration.md#the-board): nobody, or one of its Komrades. | Nobody |

- **A factory is declared once, for the fleet.**
  Its declaration is an entry of the [fleet directory](fleet.md#the-fleet-directory), so every machine knows it.
  No file on one machine defines it.
- **A Komrade belongs to one factory, and can work on all of its projects.**
- *Assumed*: **a factory has no directory of its own.**
  Each of its projects has one, and they may be anywhere on a machine.
- *Assumed*: **no address names a factory**, because the name of a project is unique in the fleet: see [address](#address).
  So a factory and a project may have the same name, as the factory `komrade` with its one project `komrade`.
- *Assumed*: **the board, the missions and the mail are the factory's**, and span its projects.
  Its hub keeps them, and the workspaces of all its projects.
- **A factory orchestrates by itself only when it says so.**
  With nobody on its board, its tasks wait for me or for a session I start.
- *Assumed*: **a factory with a project or a Komrade left is not removed**, and the refusal names each of them.

What is assumed here, and in the rest of this document, is listed in [the open questions](../open-questions.md#what-is-assumed-of-projects).

## Project

A project is a name, a directory on each machine that works on it, and its repositories: one, or several that are worked on together.
The inbox groups by it.

| Field | Meaning | Example |
|---|---|---|
| Name | What every workspace of it is named under. | `komrade` |
| Factory | The [factory](#factory) it belongs to. | `komrade` |
| Aliases | Other names that find it, in a search and in an address. | `kom` |
| Directory | Where it is on a machine. Each machine has its own: see [its directory](#its-directory). | `~/git/cruxy/komrade` |
| Repositories | The repositories it works on: those of the clones in its directory, and those I name, by URL or by host, owner and name. | `github.com/cruxy-eu/komrade` |
| Default set | The repositories a new workspace takes: see [the default set](#the-default-set). | All of them, unless it says less. |
| Codes | A short name for a repository, for each that I give one: see [a code for a repository](#a-code-for-a-repository). | None |

- **A project is declared once, for the fleet**, as its factory is.
  It takes the place of the per-machine `[projects.<name>]`, with its `paths` and `aliases`.
  Its name, its aliases and its repositories are the same on every machine, and only its directory is a machine's own.
- **A project belongs to one factory.**
  *Assumed*: I can give it to another factory with the same [hub](fleet.md#hub), and no address changes.
- **A project is the namespace of its workspaces.**
  The hub of its factory hands out their names, so no two workspaces of one [folder](#folders) share a name.
- **Two projects may share a repository.**
  Where a worktree is says whose it is, and not its repository.
- **A project with several repositories is how komrade works on several repositories at once.**

### The default set

I never select repositories: I start a workspace in a project, and it takes these.
I set them with `komrade project add` or `set`, and `--default <repo>` for each repository in it, by URL or by host, owner and name.
With `--no-default` a new workspace takes every repository of the project again.

- **A repository that I name in it is the project's**, as one is that I name with `--repo`.
  So it can name one that the machine has no clone of yet, which is [cloned](#cloning-one) when a workspace takes it.
- **Replacing the repositories with `--repo` leaves it alone.**
  One that is still in it stays the project's.

### A code for a repository

A project of several repositories has pull requests of each, and `#13` does not say of which.
So a repository can have a code, and its pull request 13 then reads `w#13`.

I give it with `komrade project add` or `set`, and `--code w=github.com/acme/widgets`.
With `--no-code` and the repository it has none again.

- **It follows the grammar of [addresses](../architecture/addresses.md#the-four-forms)**: a lowercase letter, then lowercase letters, digits and `-`, at most 16.
- **It names one repository in the whole fleet**, so `w#13` is one pull request.
  A repository has one code, from one project: another project on the same repository gives it none, and its pull requests carry it there too.
- **It is no name of a project.**
  The project `notes` and the code `notes` can both be there, of whatever repository.
- **None is made up.**
  A repository without a code has pull requests that read `#13`.
- **A code makes no repository the project's**, and it stays when `--repo` replaces the repositories or a clone goes.
  Only `--no-code`, and removing the project, take it away.
  `--no-code` is refused for a repository that has no code, or that has it from another project, which it then names.
- **The entries of `[projects.*]` in my config have codes of their own until [`[projects]` leaves](../plan.md#projects-leaves)**, so a code of a project and one of such an entry may name different repositories until then.
- **The daemon writes the codes to `repo-codes` in the state directory, for scripts**: one `code<TAB>url` for each line, the longest code first.
  It writes the file as it starts and each time a code changes, with the codes of `[projects]` for as long as the config has them.
  Where a project and an entry of `[projects]` both have a code, the file has the project's repository for it.
  A line that starts with `#` is no code; one of them names the codes that are the projects'.
  When the fleet directory cannot be read, the file keeps those, next to the codes that `[projects]` has now.

### Its directory

I declare a project by selecting a directory that is there, or by having komrade make one.

- **Everything below the directory belongs to the project.**
  The deepest directory wins: with a project at `~/git/cruxy` and one at `~/git/cruxy/komrade`, a worktree below the second belongs to the second.
- **Each machine remembers its own**, in its entry of the [fleet directory](fleet.md#the-fleet-directory), because a directory of the laptop need not be there on a devbox.
  A machine that has none for a project makes one below `[daemon] workspaces_root` when the first workspace of it is bound there.
- **No two projects have the same directory on one machine.**
- **The clones and the worktrees below it are what the machine works with.**
  It lists the worktrees as [discovered](#made-by-komrade-or-adopted), and reads the repositories from the clones.
  It looks into no hidden directory and no checkout.
- **A project may have no repository yet**, when its directory is empty or its clones have no remote.

### Removing a project

I remove one with `komrade project rm`.
What is in its directory stays.

- **A project with a workspace left stays**, and the refusal names each of them: I archive or remove them first.
  So does one whose workspaces are not known, and one in which a workspace is being started, adopted or renamed.
  A record that [cannot be read](#a-record-that-cannot-be-read) counts as a workspace.
- **A project with a workspace left whose directory cannot be read stays too**, and nothing in it ends meanwhile.
  The refusal says so, and both ways out: I bring the directory back with a clone in it, or I give the project another one that has a clone.
- **An adopted clone does not hold it back.**
  When only clones are left, the project goes, and komrade forgets them as workspaces.
  Nothing on a disk is touched: neither the clone nor a worktree of it.
  When I declare the project again, each is discovered, and komrade proposes the name it had: the same directory may have it again, and no other.
  It is the same workspace then, so its mail and the questions of its sessions are there as before.
- **A workspace that is started just as its project goes is kept**, but not listed.
  It comes back when I declare the project again with the same directory.
- **An archived workspace does not hold it back**, because it has nothing on a disk.
  Its record stays, and it is there again when I declare the project again.
- **A repository that I no longer name takes no workspace with it.**
  It stays the project's for as long as a clone or a worktree of it is below the directory.

### Folders

The directories between a project's directory and a worktree are its **folders**.
They group its workspaces, and nobody declares them.

```text
~/git/acme/platform           the project platform, with the repositories gizmos and widgets
  gizmos                      a clone
  widgets                     a clone
  main                        platform/main
    gizmos                    its worktree of gizmos
  0.19                        a folder
    main                      platform/0.19/main
      gizmos
    feat-authz                platform/0.19/feat-authz
      gizmos
      widgets
  0.20                        a folder
    main                      platform/0.20/main
      gizmos
```

- **A folder is there while something is in it.**
  A worktree in `~/git/acme/platform/0.21` makes the folder `0.21`.
- **A folder is part of the name of its workspaces**, and so of their [address](#address).
  Three workspaces of `platform` can be called `main`, each in a folder of its own.
- **A workspace started in a folder gets its worktree there**, on whichever machine it is bound to.
- **A workspace does not move to another folder**: that would change its address.
- **HQ shows a project and its folders as one path**, `platform/0.19`, over the workspaces of that folder, with a "+" that starts one there: see [headings](hq.md#headings).
- **A folder is no project.**
  It has no repositories and no default set of its own.
- **It is named after its directory**, in the grammar of [addresses](../architecture/addresses.md#the-four-forms), which lets a folder start with a digit and hold a `.`.
- **The directory that holds the worktrees of a workspace is that workspace**, and no folder: see [its layout](#its-layout-on-disk).

## Repository

A repository is a project's code on a [forge](fleet.md#forge), the same from every machine.
Its identity is the host, the owner and the name: `github.com/cruxy-eu/komrade`, `forgejo.home.lan/tom/notes`.

- **It is read from the remote of a clone.**
  A worktree's repository is what the URL of its remote `origin` names, whether the URL is written for SSH or for HTTPS.
  Case does not matter, and neither does a `.git` at the end.
  The user and the port in the URL do not either, so an SSH and an HTTPS remote of one repository name the same one.
  A clone whose `origin` is refused, because its path has an `@`, a `?` or a `#` in it, counts as having no repository: review shows no change of its branches, and the daemon logs why once, without the URL.
- **The owner is everything between the host and the name.**
  A forge with nested groups gives an owner of several segments: `gitlab.com/acme/tools/widgets` is owned by `acme/tools`.
- **A path is never a repository.**
  `/Users/tom/git/cruxy/komrade` on the laptop and `/home/tom/src/komrade` on a devbox are two clones of one repository.
- **A clone without a remote has no repository.**
  Its worktrees belong to the project they are below, and can be workspaces, and they name no [change](changes.md#change).

### Cloning one

A machine that has no clone of a repository makes one when a workspace on it needs one.
The first of these that is known is the URL it clones from:

| The URL | Example |
|---|---|
| The one I named the repository by, or else the `origin` of a clone that the machine found, in whichever project. | `ssh://git@forgejo.home.lan:2222/tom/notes.git` |
| One in the form that most checkouts from the same host have on the machine. | `https://github.com/cruxy-eu/komrade`, where the others are over HTTPS |
| The one over SSH. | `git@github.com:cruxy-eu/komrade.git` |

- **The URL is no part of the identity of a repository.**
  The [fleet directory](fleet.md#the-fleet-directory) keeps the one I named it by, and the `origin` of a clone is found and never kept.
- **It holds no secret.**
  The user and the password of an HTTPS URL are dropped as it is read, and so is the password of an SSH one.
  A URL in which a password cannot be told from the rest is refused, and no error repeats a URL that was refused.
- **The clone goes in the directory of the project, under the name of the repository**: `~/git/cruxy/komrade/docs`.
  A `.` that the name starts with is left out, because no hidden directory is looked into.
  It is a clone like any other, and is listed as [discovered](#made-by-komrade-or-adopted).
  Two repositories whose clones would have one directory, `.github` and `github`, are refused before either is made.
- **It never takes the place of something else**, and half a clone is never at its path.
  It is made in a hidden directory of its own next to that, and what a clone that was broken off left there is removed by the next one, unless something still works on it.
  Its directory counts as taken from the moment the clone is asked for, so no workspace goes there meanwhile.
- **It uses the keys of the machine it is on, and asks for nothing.**
  One that would have to ask fails, and says on which machine, and what to do there when a key was refused or the host is not known.
  Git and what it starts have no terminal to ask in.
- **A host that stops answering is given up**, and a large clone may take as long as it needs.
  Over SSH that is a minute to connect, and then a few minutes in which the host does not answer; over HTTPS it is five minutes in which nothing arrives.
  What my own configuration of ssh or git says of this goes first, unless ssh cannot say within ten seconds what that is.
  A program of my own that git runs in place of `ssh` is handed none of these options, so there komrade notices no stall.
- **What can be refused without the clone is refused before it is made**: a prompt that gives no name, a name that is taken, and a name that is the directory of the clone.
  All of it is checked again once the clone is there.
- **The workspace waits for it, and nothing else does.**
  When it fails, the workspace is not started, and nothing of it is kept.

The repository is the [shared kernel](../townplan/README.md#districts) between workspaces and review.

## Workspace

A workspace is one directory on one machine for one piece of work.
Its identity is its project, its folders and its name: `komrade/fix-inbox`.

- **A workspace has one worktree for each repository it touches, and never two of one repository.**
  That worktree may carry a [stack](#a-stack-in-a-workspace) of branches.
- **A workspace exists with or without sessions.**
  In the picker, opening a workspace that has none starts a terminal session in it.
  HQ shows it and starts nothing, and offers an agent or a plain shell: see [its tabs](hq.md#the-tabs-of-a-workspace).
- **A workspace is on one machine.**
  It is bound to that machine once, and never moves.
  Work moves between machines as branches, through their forge.

### Its layout on disk

| The project has | The directory of a workspace |
|---|---|
| One repository | The worktree itself: `komrade/fix-inbox`. |
| Several repositories | A directory that holds a worktree for each repository the workspace touches, named after its repository: `platform/fix-links/gizmos`, `platform/fix-links/widgets`. |

- *Assumed*: **in a project of several repositories that directory is always there**, also around one worktree.
  So [another repository can join](#adding-a-repository) and nothing moves.
- **The layout is decided when the workspace is made, and kept with it.**
  A project that gets a second repository later changes no workspace that is there.
- **An adopted worktree is the workspace's directory itself**, in every project, because [nothing is moved](#made-by-komrade-or-adopted).
- **A session starts in the workspace's directory.**
  In a project of several repositories that is the directory above the worktrees, so an agent sees them side by side.
  What the repositories tell an agent in files such as `AGENTS.md` is not in that directory: that is [open](../open-questions.md#the-instructions-of-the-repositories).
- **The worktrees of one repository share the machine's clone of it**, as git worktrees do.
  A machine that has no clone of a repository [makes one](#cloning-one) when a workspace bound to it needs one.

### Its name

| Rule | Why |
|---|---|
| It is unique in its folder of its project. | The project, the folders and the name are its identity, and its address. |
| It is never reused, but after a start that [took everything back](#what-it-starts-from), and by a clone that was [forgotten with its project](#removing-a-project), in the same directory. | Mail, the journal and old reviews name it, and must not reach a new workspace by mistake. That clone is no new one: it never went, and keeps when it was placed. |
| It names no machine. | A workspace is found by what it is for, wherever it runs. |
| Its hub hands it out. | A project has one writer, so two machines never hand out one name. |

A name is made from the prompt a workspace was started with, as komrade names a branch today: `fix-inbox`.
When it is taken, or was taken once, a number follows: `fix-inbox-2`.
Its branch gets the same number, and a branch or a directory that is there already counts as taken too.
The branch of an [archived](#the-life-of-a-workspace) workspace is there for as long as git has it, and no longer.
A name that I set myself is refused when it is taken, and only its branch gets a number.

The name of an adopted workspace is mine to set.
komrade proposes one from its directory, in the grammar of names: `api_v2` gives `api-v2`.
A name that is taken, or was taken once, is refused, and I choose another.

### What it starts from

I start a workspace from a prompt, or from something that is there already.
I name the project, and komrade knows the repositories.
HQ asks for the rest in [one input](hq.md#the-smart-input).

| It starts from | Its name | Its branch | Its repositories |
|---|---|---|---|
| A name or a prompt | Made from it. | A new one. | The [default set](#the-default-set) of the project. `komrade workspace start` takes others with `--repo`. |
| An issue | Made from its title. | A new one, `1234-<name>`. | The repository of the issue. |
| A pull request | Made from its title. | The branch of the pull request, checked out as it is. | Its repository. |
| A branch that exists | Made from its last part. | That branch, checked out as it is. | The repository that has it. |

- **Another repository of the project can [join later](#adding-a-repository)**, whatever the workspace started from.
- **A new branch starts from the base I name**, in each repository that has it, and from the default branch in the others.
  It starts from the base as `origin` had it when it was last fetched, because the branch of that name in the clone may be old.
  The one in the clone is the base only when it has commits that `origin` does not have, or when `origin` does not have it.
  Which of the two it is in each repository is said before anything is made.
- **A branch that only `origin` has is made from it, and follows it.**
  A tag or another remote with that name changes nothing.
  One that the clone has is checked out as it is there, and when it is behind `origin`, that is said before.
  The branch of a pull request that was never fetched is fetched first, when the workspace is started.
- **A name that git takes for no branch is refused** when it is typed: `-lead`, `a..b`, `x.lock` and `HEAD` are none.
- **A branch that a worktree has checked out is not checked out twice.**
  When a workspace has it, that workspace is opened instead, and when a worktree has it that nobody adopted, that one can be adopted.
  That is asked of git, for each clone, so a worktree outside every project counts too.
- **A name, and a branch, that I set myself come before what is made from the source.**

- **What I typed is read in one place**, by the hub of the factory (`propose-workspace`), so that HQ, the CLI and the picker read it alike.
  It says what would be made, or what is there already, and I start just that.
- **A workspace that was proposed is not made twice.**
  It is started under the name and on the branch that were proposed, and both are refused once they are taken.
- **A start that fails takes back what it made**: its worktrees, the branches that it made, and the name.
  When it is not certain that something is as komrade made it, it stays, and then the workspace stays too, as unfinished, and the refusal says what is left.
  So a worktree stays with any file in it that git did not check out, also one that git ignores, as `.env`.
  A branch goes only when this start made it, it is at the same commit still, and no worktree has it checked out.
  While a session is in the workspace, or when it is not known whether one is, none of its worktrees goes, and the refusal names them.
  The directory of the workspace stays too when a session is in it, or something that komrade did not make, and the refusal names it with the reason, also when no worktree is left: the next workspace cannot have its name.
- **A number is looked up by [review](changes.md)**, on the forge of each repository of the project, and nothing of the answer is kept.
  The number of a repository that I name, `gizmos#1234` or its code, is looked up there alone.
- **Words of a title are looked for by review too**, in the open pull requests that it knows, and on the forges when the client asks for that.
  They stay a name first: what has them in its title is listed below it.
  What the forges found is remembered for a minute, in memory alone.
- **A pull request from a fork starts no workspace**: its branch is in another repository.

### Placement

A workspace says where it may run, and its hub [binds](fleet.md#placement) it to one machine.

| Placement | Means |
|---|---|
| `anywhere` | The hub picks a machine. The default. |
| A machine | That machine, by its name: `devbox`. |
| A label | A machine that carries it: `always-on`. |

- **A workspace is bound once.**
  Its worktrees and their uncommitted work are on that machine, so it never moves.
- **What picks the machine for `anywhere` is [open](../open-questions.md#what-picks-the-machine).**

### Made by komrade, or adopted

| How | What happens |
|---|---|
| Made | I start a workspace in a project, with a prompt. The hub names it and binds it, and its machine makes its worktrees. |
| Adopted | A machine finds a worktree below the directory of a project that I made by hand, and states it as discovered. I adopt it, under [a name](#its-name) I may set, and the hub keeps it as a workspace of that project. |

- **An adopted workspace is a workspace like any other.**
  Its sessions, its changes and its address work the same.
- **Nothing is adopted by itself.**
  A worktree that a machine finds below the directory of a project is a **discovered worktree** until I adopt it, also when a session runs in it.
  The picker and `komrade workspace list` list the discovered worktrees of a project after its workspaces, in their folders.
  HQ has them [behind one line](hq.md#worktrees-that-are-not-adopted), in a menu that adopts the one I choose.
- **A discovered worktree is no workspace.**
  It has no name, no address and no mail, and the hub keeps nothing of it.
  A session in it is a [free session](sessions.md#the-free-session), and becomes a session of the workspace when I adopt it.
- **Nothing is made again that exists.**
  The adoption is answered once that is kept, so that no `komrade session rm` removes the worktree with a session in it any more.
  When it cannot be kept, the answer says so: the worktree is the workspace then, and komrade tries again.
  Adopting takes the worktree as it is, where it is.
- **A directory in a worktree stands for that worktree.**
  `komrade workspace adopt` takes the nearest worktree around the path I name, so one inside another is never mistaken for the outer one, and says which it adopted.
  A submodule is part of the worktree it is in, and stands for that one.

### How a worktree is found

A machine searches the directories of its projects for worktrees, and tells the hub what is there.

| When | Why |
|---|---|
| The daemon starts, a project is declared, or its directory is another one. | Nothing is known of it yet. |
| Every five minutes. | I make and remove worktrees by hand. |
| Git has a worktree that is not known, or one that is known is gone, while someone follows the inbox. | The machine [hears it from git's own files](changes.md#what-wakes-the-rows) then. |
| Somebody begins to follow the tree, as the picker does. | What was known may be five minutes old, and of [what is in no project](#the-worktrees-in-no-project) hours. |
| I refresh the inbox. | What was heard may not be all. |
| I adopt a worktree that is not known. | I made it since the last search, so the request waits for one that began after I asked. |

- **It searches also while nobody looks**, because it costs little: some twenty checkouts take about ten milliseconds, and a hundred and fifty about a second.
  It reads directories and git's own files, starts no process, and asks no forge.
- **A search that finds the same says nothing**: nothing is stated, published or written.
- **Without a project only [what is in none](#the-worktrees-in-no-project) is searched for**, and nothing in a project without a directory on this machine.
- **The tree says how far it is**: that it was not all searched yet since the daemon started, or that it is searched again because somebody began to look.
  So a client shows what is known at once, and takes nothing for gone before the first search ended.
  A first search that failed is over, and did not find everything: the inbox takes nothing for gone until one did not fail.
- **Each directory is searched by itself**, and never twice at once.
  One that is slow, or on a disk that is gone, holds up only the projects in it.
  The directory of a project below that of another is searched with the outer one.
- **A directory that cannot be read is not an empty one.**
  What was known in it stays known, and the next search that can read it says what is there.
  When it is the directory of a project, or one around that, the project is unavailable and says why, and nothing in it is started, adopted or removed.
  A directory that is not there cannot be read either: its disk may be missing.
  A search that breaks off counts as one that could read nothing.
- **What cannot be read is in the log once**, until it can be, or cannot for another reason.
  That goes for a checkout that git cannot read too.
- **What komrade makes or removes meanwhile counts.**
  A search that ran while a clone or a worktree came or went is done again, and what it found is left out.
  So is one that ran when I refreshed the inbox, or when git had a worktree that is not known: it may have passed that one.
- **Five minutes is no setting.**

### The worktrees in no project

Until `[projects]` of the user's config leaves, a machine also looks for worktrees that are in no project.
So nothing disappears from a client before I declared a project for it.

- **It looks in the directories of `[projects]`, one level deep, and in the repositories that sessions live in.**
  Every worktree of a repository that it finds is one, wherever it is.
- **Each says which entry of `[projects]` it is of**: what its directory is called, also under each alias of the entry.
- **Each is measured, cleaned and [removed](#removing-a-worktree) like one in a project**, with the same checks.
  It cannot be adopted.
- **One that I declare a project around stays in this list until that project is searched.**
  So its row never goes in between, and keeps its ID.
- **It looks once as the daemon starts, and after that only while somebody looks or asks.**
  While a client follows the tree or the inbox it looks with each search and when a session starts or ends, and every ten seconds while one follows the tree.
  When the sessions cannot be listed, what was known stays.

All of this leaves with `[projects]`, in the step after I declared my projects.

### Adding a repository

A workspace takes the default set, and the work may turn out to touch another repository of the project.
I add it with "Add widgets" in [the palette](hq.md#command-palette) or in [the "+" after its tabs](hq.md#the-tabs-of-a-workspace), and an agent with `komrade workspace add-repo kp/0.19/api widgets`.
Both are one operation, `add-repository`.

- **The new worktree is next to the others, on the branch of the workspace**: the one it was started on.
  When the repository has that branch it is checked out as it is, and otherwise it is made, from what the other repositories of the workspace started from.
  In a stacked workspace that is the branch of its parent.
  A repository that has no such branch starts from its default branch.
- **Nothing else changes**: no worktree moves, no session ends, and an agent that works there sees one more directory.
- **A repository that the machine has no clone of is [cloned](#cloning-one) first.**
- **It is refused, and nothing is made,** when the repository is none of the project's, when the workspace has it already, when another worktree has that branch checked out, and when something is in the way.
- *Assumed*: **it is refused in a workspace whose directory is the worktree itself**: one that I adopted, or that was made while its project had one repository.
  A second worktree has no place there, and komrade moves nothing on a disk by itself.
  The refusal says so, and what does work: start a workspace from its branch once that one is archived.
- **When its worktree cannot be made, the workspace is as it was before.**
  Something of the worktree may be left that is not certainly komrade's own to remove.
  Then it stays, the workspace keeps the repository and says why it is not finished, and adding the same one again goes on with it.
  No other can join until then.
- **Several that are added at once join one after another**, and one that is added twice joins once.
- **One that was cut off is [finished](#what-was-cut-off)** as the making of a workspace is.
- **Taking a repository out of a workspace is not there.**

### The primary workspace

The main checkout of a repository, the clone itself, is the **primary workspace** of that repository on its machine: `komrade/main`.

- **It is discovered and adopted like every other worktree**, and then lists with the rest of its project.
- **komrade says that it is the clone itself** when I adopt it, because removing it is not like removing another.
- **It is not archived or removed while it is a workspace.**
  komrade refuses, because every branch and every worktree of the repository would go with it.
  It is a workspace until [its project is removed](#removing-a-project).
- **A clone that nobody adopted can be [removed whole](#removing-a-worktree)**, `.git` included, and only once I type its name.

### The parent workspace

A workspace may have a **parent** workspace, in the same factory.
One that is stacked on its parent is in the same project too, and *assumed*: one that was dispatched may be in another project of the factory.

| It is a child because | Example |
|---|---|
| It was stacked on its parent: its base branch is a branch of the parent's stack. | `komrade/inbox-search` on `komrade/fix-inbox` |
| It was dispatched from its parent: a session there started it, for a [dispatch](orchestration.md#dispatch). | A worker's workspace under its coordinator's |

- **A child is shown nested under its parent**, in HQ and in the picker, and HQ says which of the two it is: `on fix-inbox` or `from fix-inbox`.
- **A parent is never its own descendant.**
- **Removing a parent leaves its children**, which then have none.

### What the hub keeps

The hub of a workspace's factory keeps what I said and what komrade decided about it:

| Field | Meaning |
|---|---|
| Name | Its name in its project, with its folders. |
| Title | What it is about, in a few words. It starts as its prompt, shortened, or as its name when it was adopted, and I may change it. One that I type is a line of 60 characters at most, without a control character. One that was kept before that was so is still read. `komrade workspace show` says it, `komrade workspace list` does when it is not the name, and words of it find the workspace. HQ and the picker [show the name](changes.md#what-the-workspaces-state). |
| Prompt | What it was started with. Absent for an adopted workspace. |
| Repositories | The repositories it touches, each with the branches of its stack, and the branch that the lowest one was started from when that was not the default branch. |
| Placement and binding | What it asked for, and the machine it was bound to. |
| Directory | Where it is below the directory of its project: `0.19/feat_authz`, and whether it is the worktree itself or [holds the worktrees](#its-layout-on-disk). An adopted worktree stays where it is, so its name need not be the one of its directory. |
| Pinned | Whether I pinned it to the top of its project. |
| Mission and dispatch | The [mission](orchestration.md#mission) and the [dispatch](orchestration.md#dispatch) that made it, when one did. |
| Parent | Its parent workspace, when it has one. |
| Unfinished | What its machine began and did not finish: making its worktrees, or removing them, and whether that was forced. See [what was cut off](#what-was-cut-off). |

How its tabs are laid out is [kept next to it](#its-tabs-and-panes).
Its sessions are not kept here: the machine that runs them keeps them, for the feature [`sessions`](sessions.md).
The names of removed workspaces are kept too, so that none is handed out again.
What is on disk and which branch is checked out is not kept: see [what is kept and what is found](#what-is-kept-and-what-is-found).

### Its tabs and panes

The hub also keeps how the tabs of a workspace are laid out in [panes](hq.md#terminal-panes), so every HQ on the same daemon shows the same, and what I do in one shows in the others.

- **It keeps which tabs there are, in which order, how the panes are split and what each side of a split takes**, and which sessions have their tab closed.
  Which tab or pane I am in, what is folded, and how wide a sidebar or a window is, is of each HQ and is not told.
- **A change says one thing that I did**, and is made on the layout as it is then.
  Of two at once both count, and when both are about the same tab or line the later one stays.
  One that names a pane or a split that is gone is refused, and changes nothing.
  Panes and splits are numbered from one count for each workspace, which is kept too, so no number ever means another one.
- **A session that nobody placed is shown behind the tabs of the first pane that has a session that is there**, from the top left, or else of the first pane.
  Nothing is written for it, and with the next change of the layout it is placed there.
  One that I start in a pane is placed in that pane by the HQ that I start it in.
- **A client that is behind takes nothing away.**
  A change says which sessions its client knows of, and any other keeps its place.
- **The tab of a session goes when komrade lets go of that session.**
  One whose terminal is only down, or that is missing because something could not be read, keeps its place, and is not shown while it is not there.
  One that ended without the daemon hearing of it goes as the daemon starts: a session without a record is let go of, but only when the IDs of all records are known, those that cannot be read among them.
- **The layout goes with the record of its workspace**, in the same transaction, and with nothing else.
  A disk or a search that fails takes nothing, and an archived workspace keeps its layout.
- **A layout that cannot be read is logged, and counts as none**: one pane.
  It is not written over until I change the layout of that workspace.
  A tab of a kind that this komrade does not know is logged and left out alone, with its pane when that has nothing else, and it is lost once the layout of that workspace is changed.
  When none can be read at all, every client is told so, none is changed, and the next change that I make has them read again first.
- **A change is told and answered at once, and saved right after**, one save at a time for each workspace, where the newest waits.
  A daemon that is killed may forget the last one.
  While I drag a line, my own HQ alone shows it: it tells the daemon once, when I let go.
- *Assumed*: a workspace has 32 panes and 500 tabs at most, with those that are closed.

### The life of a workspace

```mermaid
stateDiagram-v2
  [*] --> Asked: I start one, or a dispatch does
  [*] --> Discovered: a machine finds a worktree
  Asked --> Named: its hub names it
  Discovered --> Named: I adopt it, under a name
  Named --> Bound: its hub binds it to a machine
  Bound --> Made: that machine makes its worktrees
  Made --> InUse: a session starts, or none yet
  InUse --> Archived: I archive it
  InUse --> Removed: I remove it
  Archived --> Removed: I remove it
  Removed --> [*]
```

| State | Means |
|---|---|
| Asked | A workspace was asked for: its project, a prompt, its repositories and its placement. |
| Discovered | A machine found a worktree, and I did not adopt it. It is no workspace yet, and nothing of it is kept. |
| Named | Its hub gave it a name. |
| Bound | Its hub chose its machine. That never changes. |
| Made | Its machine made its worktrees, and says so in its status. |
| In use | It is there, with sessions or with none. |
| Archived | Its sessions ended and its worktrees were removed. Its branches stay in the clone, and its record stays at its hub. |
| Removed | Its worktrees, its sessions and its record are gone. Its name stays taken. |

- **`komrade stop` removes the workspace of the session I am in**, with every other session of komrade's in it.
  It asks first when work would be lost, or when [an agent works](#the-life-of-a-workspace) in another session of it.
  Whether the agent in my own session works is no question: that session is what I stop.
  A tmux session that I started there by hand goes on.
  In an adopted clone, [which is not removed](#the-primary-workspace), it ends only the session.
- **`komrade session rm`, and `d` on a session in the picker, end only the session**, and the workspace stays.
- **Removing or archiving refuses when work would be lost**: a change that is not committed, or commits on no remote.
  A rebase that is under way counts as such a change, also when it stopped with every file as it is committed: the files that `--autostash` put aside count, and at least one does.
  The commits of the branch that is rebased count too, though HEAD is not on it.
  So does a changed file that I told git not to look at, with `git update-index --skip-worktree` or `--assume-unchanged`; one that a sparse checkout leaves out is not there, and does not.
  Each of these counts in a submodule too, and so does a new file there, whatever git is set to say of them.
  It says what would be lost, worktree by worktree, and goes ahead once I agree to lose [exactly that](#what-was-cut-off).
  Forcing it skips the question, and covers only the paths that komrade just reported.
  Consent is per path: what changes later in a path that I named is covered, and a path that I did not name never is.
- **They refuse while an agent works in the workspace too**, and the daemon is what refuses, so the rule is the same for every client.
  It names the sessions that work, in one answer with the work that would be lost, and goes ahead once I agree to end each of them.
  Nothing has ended by then, neither for the one reason nor for the other.
  - Only an agent that [works](sessions.md#status) now holds the end back: not one that is idle, done, failed or blocked, and no plain shell.
    One whose subagent waits for me is shown as blocked, and still works while a turn of it or of another subagent runs.
  - Of a session that had an agent of which nothing is known now, komrade says that an agent may be working there.
    It may just as well have exited, which the sessions do not tell apart, so that is no reason to refuse.
  - The sessions are read last, right before the end is kept.
    An agent that works by then, and that I did not agree to, refuses it again.
  - What ends is what was read: both look for the sessions by the same directories, and the sessions are told which ones I agreed to end.
    They look once more right before the first one ends, and end none while an agent works in another.
    The answer is the same question again, with that agent in it.
  - **An end of which nothing ended leaves the workspace as it was.**
    That it goes is kept before the first session ends, and is taken back when none does: because of an agent that works, a session of somebody else in its directory, or tmux that cannot list its sessions.
    So no later start of the daemon goes on with an end that was refused.
    One that was [unfinished](#what-was-cut-off) before stays unfinished.
    When it cannot be taken back, because the disk is full for one, komrade says so, and the workspace is listed as unfinished.
    The next refusal takes it back then, to what the workspace was before.
  - An agent that removes its own workspace works itself, so I am asked.
  - When nobody can say what runs there, nothing ends.
- **Commits that a merged pull request holds are not lost.**
  A branch is safe to archive or remove when its forge says that a pull request of it was merged with its head at exactly the commit that is checked out.
  I squash-merge, and once the branch is gone from the remote and pruned here, my commits are on no remote, although their work is.
  - A commit after that one refuses, and so does a branch name that is used again for other work.
  - A change that is not committed refuses, as always.
  - Offline, what the forge [last said](changes.md#known-pull-requests) counts.
    A merge that komrade never heard of refuses.
  - Before it refuses, it asks the forge once, for that branch alone and with a short limit.
    A forge that is [switched off](changes.md#a-forge-that-is-switched-off) is not asked, and gives no answer.
    With no answer it refuses, and says that it could not ask.
    It asks for every worktree side by side, so an end waits five seconds for it at most, and every other start, adoption and end waits behind it.
  - It asks only for a worktree whose own commits are on no remote, and that I did not agree to lose.
    A worktree with no branch checked out has no pull request to ask after, and refuses.
  - It compares the commit that is checked out at that moment, and not one that was stated before.
    Right before the first file goes it looks again, and another commit keeps the worktree.
  - It covers those commits alone: files, the commits, stashes and tags of a submodule, and nested repositories refuse as always.
  - The branch stays in the clone, as it does whenever a workspace ends.
  - It rests on a forge that keeps the head of a merged pull request where it was, whatever is pushed to the branch later.
    GitHub does: that was seen on public repositories on 2026-12-22, and its documentation does not say it.
  - A pull request from a fork does not count: its branch is in another repository.
    One of a branch that I renamed here since does not count either: komrade asks by the name that is checked out.
    So a refusal names the branch and the repository that it asked about.
  - A clone has to have an `origin` that names its repository, or there is nothing to ask, and it says so.
- **It refuses too when a worktree holds another git repository or worktree**, such as one below `.claude/worktrees`, at any depth and whether git ignores it or not.
  It names every one at once, by its path, with its own uncommitted and unpushed work, and each goes only when I agree to lose that path itself.
  Git says nothing of what it ignores, and names a repository that it does not ignore as one file, so its work would go unseen.
  One without work is named too, also when a tool or a build put it there.
  One that cannot be read is said to be so, and so is a directory that cannot be searched.
  A submodule is none: its work is looked at with the worktree's, its stashes and tags too.
  A commit that only a tag holds is unpushed in a clone without a remote, and is said apart in one with a remote, which may have the tag: git does not know.
  I am asked about those too, in a nested clone as in a submodule.
  A repository that was added to git without a submodule is one.
- **A folder of a workspace that is no git repository is named too**, when it lies in a worktree or a clone that goes, with the workspace it is of.
  That is a worktree that lost its `.git`, and the directory of a workspace, also of an archived one, when it holds more than the worktrees.
  Git says nothing of its files when the outer one ignores it, and nobody can say what is in them, so they go only when I agree to that path itself.
  So it is for a workspace, for a worktree or a clone that is none, and for the worktree of a session.
  A place that a workspace names and where nothing is any more stops nothing.
  When the workspaces of a project that lies in or around the worktree were not known as komrade looked, the end is refused, with symbolic links followed.
  An end that was cut off waits then while such a project is still being read, and goes on as it was asked for.
  When the project cannot be read it gives up, and I am asked again: what I agreed to lose is what was there when I agreed.
  A project that is declared after komrade looked refuses it too, until the first file goes, and so does a workspace that gets a place in the worktree of a session.
- **A worktree somewhere else that would lose its clone is named too**, and goes without its clone only when I agree to that path itself.
  The clone may be nested in the worktree, or be the one of a submodule, checked out or not.
  The files of that worktree stay, and git cannot read them any more.
  When the worktrees of such a repository cannot be listed, the worktree stays, whatever I agree to.
- **komrade looks for all of these again right before the first file goes**, also when the removal is forced, and one that I did not name keeps the worktree.
  Only the folders that are no git repository are not looked for a second time.
- **A workspace in a worktree of another one refuses the end**, whatever I agree to, until I end that one first.
  So does a workspace whose worktree would lose its clone.
  While a project on this machine is not loaded, komrade does not know which worktrees are its workspaces, so an end that finds any of these refuses until it is.
- **Every other ignored file goes without asking**: `.env`, `target`, `node_modules`.
- **What lies next to the worktrees, in the directory that holds them, stays**: a file that an agent wrote there, or a repository that it cloned there.
  komrade removes the worktrees of the workspace alone, and that directory only when nothing is left in it.
  When it stays, the answer says so, with its path and what is in it, and asks nothing: "The directory `/git/platform/fix-links` stays: it holds `notes` and `spike`."
  Removing a workspace that was archived says it again, or removes the directory when it is empty by then.
- **A start touches nothing of a directory that stayed.**
  The name of the workspace that it was of is taken for good, so another one never goes in it.
  A directory with anything else in it is in the way too: a name that I set is refused with its path, and a name that komrade makes gets a number.
  A start that fails takes back its own worktrees alone, and leaves what came next to them.
- **Archiving or removing a workspace ends all its sessions**, those with an agent that works once I agreed to that.
  - They end once nothing speaks against the end any more, and before the first worktree goes.
    An end that is refused because I have to agree to something, or because the directory of the project is missing, ended no session.
  - A session that is not part of the workspace, but whose directory is somewhere in the workspace's, stops the end, also when I agreed to lose the work there.
    It is one with a worktree of its own, such as one below `.claude/worktrees`, or one of another workspace.
    komrade names it and its directory, and ends nothing: I end that session first.
  - When one does not end, or tmux cannot say what runs, no worktree goes, and komrade says why.
    The sessions that ended before it stay ended.
  - They have 30 seconds to end, so a tmux that hangs holds up nothing for good.
    After that the workspace stays with its worktrees, and trying again goes on from there.
    A session that komrade was ending by then may still end, and it ends no other.
  - What changes in a worktree after komrade looked can still stop the end, and its sessions have ended by then.
  - Trying again ends the sessions that were started since, too.
  - What runs in a checkout of somebody else, which is where a worktree of the workspace was to be, is not part of it, and goes on.
  - A tmux session that I started in its directory by hand is [not part of it](sessions.md#what-the-picker-and-hq-list), and goes on.
- **Ending a session ends that session alone**: its workspace and its worktrees stay, also those of a worktree that I adopted.
- **A machine that does not answer cannot remove what it holds.**
  The workspace stays as it was, greyed, until its machine is back.

### What was cut off

A daemon can end while it makes the worktrees of a workspace, or removes them.
What it began is kept before it touches the first one, and the daemon that starts next finishes it.

| Cut off | What is finished |
|---|---|
| Making the worktrees | The ones that are missing are made, on the branch of the workspace: the one that is there, or a new one from the base that was kept. A clone that is gone is made first. |
| [Adding a repository](#adding-a-repository) | Its worktree is made in the same way. Another one that is missing stays away: I removed it by hand. |
| Archiving or removing | The worktrees that are left are removed, and then the record of a removed workspace. |
| A clone that a new workspace, or a repository that joins one, waited for | Nothing: that was not kept yet, and I ask for it again. |

- **Work that would be lost is looked at again.**
  It is lost only when I agreed to lose the work of every worktree of the workspace, none was forgotten, and the removal really was cut off, and only while every worktree that is left still has a branch of the workspace checked out, which is read again right before.
- **An end is unfinished once something of it ended, or may have.**
  A session that does not end, and an answer that takes longer than 30 seconds, do not tell whether another one ended by then, so the next start goes on with it.
  I am told so when it happens, and again in the question when I try once more: a no then does not call the earlier end off.
- **Forcing counts for one try.**
  A forced removal is one with the consent to lose the work of the worktrees that it names.
  Once komrade said that a forced removal failed, the next try, also the one of the next start, refuses when work would be lost, until I force it again.
  When the disk does not take that, komrade says that the next start may still lose the work, and not that it stops when work would be lost, and tries to keep it again with the next refusal.
- **Nothing is removed through a symbolic link**, at the path of a worktree or between it and the directory of its project: it may lead to a worktree that I moved.
- **What is in the way stays as it is.**
  A directory at the path of a worktree, a worktree of another repository there, and a branch that is checked out elsewhere are neither overwritten nor removed.
- **A worktree that was cut off while it was made or taken back is cleared away, and made again.**
  One that has every file by then is kept as it is, and one that was being taken back stays when a file came into it.
  Git locks a worktree while it makes it, and komrade takes one for its own only when that lock is there, at the path, in the clone and on the branch of the workspace.
  No git that komrade started may still work in that clone, also none that outlived its daemon, and every file there must be one that git put there, whole or cut off, with nothing else staged.
  A file of the commit that I shortened or emptied there looks like one that git cut off, and is made whole again.
  Otherwise it stays, and komrade says why.
  Archiving and removing follow the same rules, but when they are forced the files of others go too.
- **A worktree counts as removed once no file of it is left.**
  komrade locks it with a reason of its own before the first file goes, and its `.git` goes last, so what a removal that was cut off left is still known as that worktree.
  The next one goes on from there: what was committed or is ignored goes, and a file that came or changed since stays, unless the removal was forced.
  Then the workspace stays listed, and komrade says which directory is left.
  A submodule goes the same way, its `.git` last, and one that lost its `.git` and still holds files is somebody's.
  When I delete the directory by hand meanwhile, the next try only has git forget the worktree, so that its branch is free again.
  For that komrade looks for the clone in the directory of the project, and finds none elsewhere.
- **That a worktree is gone needs proof**: the directory of the project can be read and is not empty, as the place of a missing disk is, and so can every clone in it, unless the one that knew the worktree is found.
  Otherwise the workspace stays, and komrade names each worktree that it did not find, with that reason.
- **Agreeing to forget is not agreeing to lose work.**
  When a worktree was not found, I can agree to forget it, by its place, and the workspace ends and says where nothing was found.
  One that is there after all is not removed: komrade says what work would be lost, or that it is there again.
- **Files that lost their `.git` stay, whatever I agree to.**
  Nobody can say what is in them, so komrade deletes none of them, and no empty directory there.
  Their worktree is something to forget: komrade says that its `.git` is gone, and that the files stay.
  Once I agree the workspace ends, and komrade says where they are.
  Its other worktrees go as always, each with its own question.
  Git goes on listing the worktree, so its branch counts as checked out there: no workspace starts on it until I run `git worktree prune` in the clone.
  When a removal was cut off there before, git holds it locked, and `git worktree unlock` comes first.
  A `.git` that is there and cannot be read is not this case, and neither is a directory that cannot be read: those are refused.
- **Agreeing to lose work names its worktrees too**, once I heard what is in them.
  Naming a worktree does not name the repositories in it.
  Work in any other worktree of the workspace stops the end, also in one that was missing when I was told and is back, and one that is not found is not forgotten.
- **komrade says at once everything that I have to agree to**, and one end can have every consent.
  It looks at every worktree before it removes the first, so an end that is refused for one removes none.
  What changes in a worktree after that look can still stop the end halfway.
  Every consent counts for one try, and an end that was cut off has none to forget, to lose a repository in a worktree, or to end a session whose agent works: it refuses, and I am asked again.
- **While the directory of the project itself cannot be read, or is missing, nothing ends**, whatever I agree to: the project is [unavailable](#how-a-worktree-is-found).
- **Nothing is made in a project that is empty and had something**: its disk may be missing, and what komrade clones there would hide that.
  It had something when it has, or had, a workspace on this machine, or when a search found a clone or a worktree in it since the daemon started.
  That komrade removed the last worktree itself does not count, until the daemon starts again.
  The project is unavailable with that reason, until something is in it: when nothing is missing, as after I gave it another directory, I put a clone there.
  A project that never had anything starts empty.
- **komrade looks again before it makes something in a directory that may be gone**: when I start a workspace in a project that was found empty, and before it clones into one that had something.
  So a start that was refused is right at once when I ask again, and needs no wait for the next search.
- **A disk below the directory of a project is not told apart.**
  When one that is mounted there is missing, the worktree on it counts as gone: the record is forgotten, and the files on that disk stay.
- **A worktree whose clone is on a missing disk is still there.**
  komrade cannot read its work, says so, and refuses to end the workspace.
  When I agree to lose the work of that worktree, its files are deleted, also what was not committed; its commits are in the clone.
- **A disk that comes back later** has what was tried without it tried again at the next start of the daemon, or when I ask.
- **The work is looked at twice**: before komrade locks the worktree, and once more before the first file goes.
- **komrade knows only the git that it started.**
  It does not see a `git worktree add` that I run myself, at the same path and on the same branch.
- **A git that outlives its daemon is left to end.**
  The workspace is reported as not finished, and is tried again with the search of every five minutes, until that git ended.
  So is an end that I asked for and that met such a git, as the next start of the daemon would: work that would be lost by then stops it, whatever I agreed to for the first try.
  Everything that ran there had ended by the first try, so whoever is there by then came since: one session stops the end too, whatever runs in it, and so does not knowing who is there.
  Then it waits for me, or for the next start of the daemon.
- **A worktree on which git did not write the branch yet is reported and stays**, because nothing says whose it is.
- **What cannot be finished holds up no other workspace, and says why.**
  It is tried once for each start of the daemon, unless only a git that is still at work was in the way, also when its project is removed and declared again meanwhile.
  A request that is refused before anything was tried changes nothing about that.
  The workspace shows the reason of the last try, until it is finished, is tried again, or the daemon starts again: the reason is not kept.
  It stays unfinished, and the next start of the daemon tries it once more.
  Meanwhile I can archive or remove the workspace, which leaves what is in the way where it is.
- **A workspace that was cut off gets its worktrees, and no first session.**
  [The host](../architecture/control-plane.md#starting-a-workspace-with-its-session) keeps nowhere what that session was to run, and the next daemon does not start it.
- **A worktree that I delete by hand does not come back.**
  The workspace stays listed without its directory, until I archive or remove it.
- **Only while its workspace was still being made is it made again**, because one that I deleted then looks like one that was never made.
  It gets the branch it had, with every commit on it, so nothing more is lost than what I deleted.
  Git still knows the one that is gone, and komrade has it forget that one first.
  It does not when I locked it, when it was on another branch, or when git still has staged changes or clones of submodules of it: then komrade says so.
  One that I moved out of the directory of the project without git's `worktree move` is forgotten too: its files stay, and are no worktree any more.
- **A workspace that was kept before komrade kept this counts as finished**, unless its removal had begun: that is finished as one that was not forced.

### A record that cannot be read

A later komrade may have kept a workspace in a form that this one does not know, or its record is damaged.
One that names a repository twice is damaged too, and so is one with two repositories for one directory.
Why it cannot be read names that repository, or that directory.

- **It holds up no other workspace.**
  The project is ready, and lists the record by its address, with its directory when that can still be read, and with why the rest cannot.
- **Its name stays taken**, and it holds back `komrade project rm` until it is dropped.
- **Nothing is done to it but dropping it.**
  It cannot be archived or removed, because what is in it is not known.
- **Dropping the record touches nothing else**: not its directory, not its branches, and no session in it ends.
  Its name was used, so it stays taken.
  What is in its directory is discovered from then on.
- **A worktree in its directory is not discovered before that**, and is neither adopted nor removed.
  When the directory cannot be read from the record, it is the one that the address proposes.
- **A record whose address is none is left out**, and is in the log.

### Removing a worktree

I can remove a [discovered](#made-by-komrade-or-adopted) worktree without adopting it first, and a whole clone that nobody adopted.
A worktree of a workspace goes with its workspace, and only so.

- **The two are asked for apart.**
  A request to remove a worktree is refused for a clone, and one to remove a clone for anything else.
  A client has me type the name of a clone before it asks.
- **Removing a worktree keeps its branch**, in its clone.
- **Removing a clone removes every branch in it**, so its work is what is in no remote on any of them, in a stash, or in its checkout.
  No forge is asked whether a branch was merged.
  A submodule that is not checked out any more counts too, as git keeps its commits in the clone, and so does a worktree that is inside `.git`.
- **Work that would be lost has to be agreed to**, by the path of each, as [for a workspace](#the-life-of-a-workspace).
  So has each worktree elsewhere of a clone that goes, also of one that is nested or a submodule's: its files stay, and it is no worktree any more.
  A clone whose work cannot be read says which worktrees it has all the same, and one whose worktrees cannot be listed stays, whatever I agree to.
- **A session there ends only when the request names it.**
  A session that it does not name holds the removal back, and komrade answers with every session there.
  Those that it names end once every check passed, busy or not, and only then does the worktree go: a refusal has ended nothing.
  When one does not end, the worktree stays.
  So does it in the rare case that work turns up, or the disk fails, after they ended.
  The answer then says which sessions ended, and whether some of the files may be gone.
- **A clone that is gone may leave files behind**, when the disk does not let komrade delete them.
  The answer says what is left and where: a hidden directory next to where the clone was.
- **A shell that komrade started there ends once the worktree is gone**, and holds nothing back.
- **A tmux session that I started there by hand goes on**, and holds nothing back.
  So does a shell that does not say that komrade started it, such as one from before komrade had them say so.
- **Nothing with a workspace in it is removed**, nor is a clone of which a workspace has a worktree, or one that holds the directory of a project.
  What counts is where each really is, with every symbolic link followed.
  While the workspaces of a project with a directory on the machine are not known, nothing is removed.
- **It works for [a worktree in no project](#the-worktrees-in-no-project) too**, as long as those are looked for.
  One that komrade does not know is looked for once more, and then refused.

### Build directories

A build leaves directories such as `target` and `node_modules` in a worktree, often of many gigabytes.

- **komrade measures them only while a client looks at them**, for the project that it looks at, or for what is in none, one worktree after another.
  It says what each directory takes.
  It measures again with each [search](#how-a-worktree-is-found), and once they were cleaned.
  Who looks later sees what was measured last at once.
- **Cleaning removes those of one worktree**, of a workspace or discovered.
  A worktree that komrade does not know is refused.
- **Only what git ignores goes**, and nothing that holds a file git tracks.
  A symbolic link is not followed, and another repository in the worktree is left alone.
- **A build directory with another repository or worktree in it stays whole**, because its work may be nowhere else.
  So does one that cannot be searched for that.
  The answer names each, and what they take is not measured.

### What a client is shown

The live state of `workspaces` is the tree of every project: its folders, and in each its workspaces with the worktrees that were found of them, and its discovered worktrees.

- **An archived workspace is in it, and says since when**, because its name stays taken and its record stays.
  A client leaves it out of its list, unless I ask for it.
- **A worktree at the place of an archived workspace is not that workspace's.**
  I made it since, so it is discovered, and removing the archived workspace leaves it alone.
- **A project says whether what is listed is everything.**
  Until its workspaces were read and its directory was searched, nothing in it is started, adopted or removed.
  One that is unavailable lists what was known last.
  When what was kept of its workspaces could not be read, it is read again with each search, also with the one for somebody who begins to look.

The operations and the form are in [the control plane](../architecture/control-plane.md#workspaces-on-the-control-plane).

## Worktree

A worktree is git's: one checkout of one repository, inside a workspace.
Its identity is its machine and its path.

| Field | Meaning |
|---|---|
| Path | Where it is on its machine. |
| Repository | The [repository](#repository) of its clone. |
| Branch | What it has checked out, or the branch that is rebased in it, for which git detaches HEAD. Absent when HEAD is detached for anything else. |

- **A worktree is found, never kept.**
  Git and the file system are where it lives, and its machine reads it again when asked.
- **A worktree belongs to one workspace.**
  A [discovered](#made-by-komrade-or-adopted) one belongs to none until I adopt it.
- **A worktree outside the directory of every project is listed apart, under the projects.**
  Those are the ones [it looks for](#the-worktrees-in-no-project).
  It cannot be adopted, and a session in it is a [free session](sessions.md#the-free-session).

## A stack in a workspace

A workspace's worktree may carry a **stack** of branches, each based on the one below it, with one checked out at a time.

- **The workspace has one change for each branch of its stack.**
  A layer that is not checked out is still a change, with its own pull request.
- **Review reads each branch from git, in its own clones**, never from the worktree.
  So every layer has its diff, whichever is checked out.
- **The inbox shows the stack under the workspace, as a tree**, as [a stack](changes.md#stack) is drawn today.

A stack can also run across workspaces: a child workspace stacked on a branch of its parent's stack.

| A stack | Is used when |
|---|---|
| Inside one workspace | One session works the layers one after another: it splits its own work, or rebases a layer below it. |
| Across a parent and its children | Several sessions work on layers at the same time, each in a workspace of its own. |

- **Today's worktrees, one for each layer of a stack, are discovered, and each that I adopt becomes a workspace of its own.**
  The one whose branch is the base branch of another becomes that one's parent once both are adopted, so the stack shows nested as before.

## Several repositories

A project may have several repositories: `gmq` works on `github.com/cruxy-eu/gmq` and `github.com/cruxy-eu/gmq-docs`.

- **A workspace takes the project's [default set](#the-default-set), or the one repository that its pull request, its issue or its branch is of.**
  Any other of the project [can join](#adding-a-repository), and never one that is not its project's.
- **Its worktrees share one branch name**, so an agent changes them together and their pull requests are found together.
- **Each repository has its own stack.**
  A layer of the stack is one branch name across the repositories that have it.
- **There is a pull request for each repository and layer**, and so a change for each.

```text
gmq/kafka-4-upgrade
  gmq         kafka-4-upgrade        #212   1/2
              kafka-4-config         #214   2/2
  gmq-docs    kafka-4-upgrade        #31
```

## The sessions of a workspace

A workspace is one of the [places](sessions.md#its-place) of a session, and the feature [`sessions`](sessions.md) owns its sessions.
A session can also live in the home of a Komrade, or in no place at all.

- **A workspace has several sessions, or none.**
- **A session of a workspace starts in its directory, on its machine**, and its name is unique in the workspace.
  That machine hands the name out, because a workspace is on one machine.
- **The hub keeps no session.**
  The machine that runs a session keeps it.
- **Neither feature names the other.**
  When a workspace is started with its first session, [the host](../architecture/control-plane.md#starting-a-workspace-with-its-session) asks `sessions` for that once the workspace is made.
  When a worktree is adopted, `workspaces` asks for what runs there to become part of the workspace, and before the worktrees of one go, for what runs there to end, both through a contract that the host fills with `sessions`.
  Once it was archived or removed, the host routes that to `sessions` too, which ends what was started meanwhile.
- **The inbox joins the two.**
  It lists the sessions that `sessions` states under the row of their workspace, and works out the [roll-up](sessions.md#status) of the workspace, which is the dot on its row.

What a session is, its agent, its status and what the picker and HQ list are in [sessions](sessions.md).

## Address

An address names who mail goes to, and who did something in the [journal](journal.md).
It names no machine.

| Form | Example | Names |
|---|---|---|
| A name | `tom`, `yuri` | Me, or a [Komrade](komrades.md). |
| `project/workspace` | `komrade/fix-inbox`, or `platform/0.19/main` in a [folder](#folders) | A workspace. Its mail goes to its [main session](sessions.md#session). |
| `session@project/workspace` | `claude@komrade/fix-inbox` | One session in a workspace. |
| `komrade@project/workspace` | `yuri@komrade/fix-inbox` | The session in which a Komrade sits in a workspace. |

- **The project is the namespace, and its name is unique in the fleet.**
  So an address names no factory: which one a project belongs to is in the fleet directory.
  The hub of that factory hands out the names of its workspaces, and the machine of a workspace the names of its sessions, so an address is unique without asking anyone else.
  An alias of a project works in an address: `kom/fix-inbox` is `komrade/fix-inbox`.

The grammar, where each mailbox lives, how an address is resolved and who a sender is are in [addresses](../architecture/addresses.md).

## What is kept and what is found

The hub of a factory keeps its workspaces as resources, on the model of [kibernetika](fleet.md#what-komrade-takes-from-kubernetes-and-what-not): a spec that says what should be, and a status that says what is.

| Part | Holds | Written by | Kept |
|---|---|---|---|
| Spec | What [the hub keeps](#what-the-hub-keeps): name, title, prompt, repositories, placement, parent. | The hub, from what I or a session asked. | In the hub's [archive](reviewing.md#the-archive). |
| Binding | The machine it was bound to. | The hub, once. | With the spec. |
| Status | Its directory, each worktree with its checked-out branch, and since when. | Its machine alone. | Never. The hub holds the last one it was sent. |

- **Its machine is the only one that knows what runs on it.**
  tmux, git and the file system are the truth, and the machine reads them again when asked.
- **Its machine makes the spec true.**
  It compares what is bound to it with what is there, and acts: a clone, a worktree per repository.
  Once the worktrees are made, [the host](../architecture/control-plane.md#starting-a-workspace-with-its-session) asks `sessions` for the first session.
  See [the machine reconciles](../architecture/fleet.md#the-machine-reconciles).
- **Found, and never kept**: worktrees, and which branch is checked out.
  What is found of a session is in [sessions](sessions.md#what-is-found-and-not-kept).

## Aggregates

### Factory and project

| | |
|---|---|
| **Root** | The [fleet directory](fleet.md#the-fleet-directory), `FleetDirectory` in `komrade_fleet`, of which a factory, `Factory`, and a project, `Project`, are entities. `komrade_workspaces` hears of each project through the fleet's events. |
| **Identifier** | A `FactoryName`, and a `ProjectName`. |
| **Entities** | None. |
| **Value objects** | Of a factory: its aliases, each a `FactoryName`; its hub, a `MachineName`; its board worker, nobody or a `KomradeName`. Of a project: its factory, a `FactoryName`; its aliases, each a `ProjectName`; its directory on each machine, in the entry of that machine; its repositories, each a `Repository`, with the URL I named it by when I did, and the default set among them; the code of a repository, a `RepositoryCode`. |
| **Store** | The [fleet directory](fleet.md#the-fleet-directory), where each is one entry, saved whole and copied to every machine. |

Invariants:

- A name or an alias is of one factory of the fleet at most, and of one project at most.
- A project names a factory that is there.
- A factory has one hub, which is the hub of its projects.
- Its board worker is a Komrade of the factory.
- The default set of a project is among its repositories, of which there may be none yet.
- A code names one repository of the fleet, and a repository has its code from one project.
- The directory of a project on a machine is no other project's there.

### Workspace

| | |
|---|---|
| **Root** | `Workspace`, in `komrade_workspaces`. |
| **Identifier** | Its `ProjectName`, its folders, each a `FolderName`, and its `WorkspaceName`. |
| **Entities** | None. |
| **Value objects** | Its title and prompt, when it was placed at its address, which tells it from the next one there, its repositories with the branches of each stack, its placement and binding, pinned, its mission and dispatch, and its parent. |
| **Store** | `WorkspaceStore`, at the hub of its factory, in the archive: load every root of a project, save one, remove one. |

Invariants:

- It has one worktree for each repository it touches, and never two of one repository.
- No two of its repositories have one name, also not in another case: the worktree of each is named after it.
- The directory of one with several repositories holds their worktrees, and is none itself.
- A repository joins it only while its worktrees are all made, and it is neither archived nor being removed.
- Each of its repositories is one of its project's.
- Its name is unique in its folder of its project, and is [never reused](#its-name) there but in the two cases that its rules name.
- It is bound once, and its binding never changes.
- It is placed at its address once, and the moment of that never changes.
- Its parent is in a project of the same factory, and it is not its parent's ancestor.
- A branch of a repository belongs to one workspace of its project at most.
  One that is archived has let go of it, once its worktrees are gone.

### The layout of the panes

| | |
|---|---|
| **Root** | `PaneLayout`, in `komrade_workspaces`. It is a root of its own, so that moving a tab waits for no clone. |
| **Identifier** | The address of its workspace. |
| **Entities** | A pane and a split, each with its number. |
| **Value objects** | A tab: a session, by its ID, or Changes. The direction of a split, and the share of its first side. The sessions whose tab is closed. |
| **Store** | `LayoutStore`, at the hub, in the archive next to the workspaces: load every root, save one. It goes with its workspace, through the store of that. |

Invariants:

- A tab is in one pane at most, and a closed one in none.
- Only a pane that is alone has no tab.
- No number is given twice.

### What is no aggregate

| Thing | Why |
|---|---|
| Worktree | It is found, not kept: git and the file system are where it lives. |
| Repository | It is a value object: two repositories with the same host, owner and name are the same. |

## Decided and open

Decided:

- The workspace is the core unit, and it is addressable.
- A factory has projects and Komrades, a project has one or more repositories, and a workspace belongs to one project.
- I start a workspace in a project, and select no repositories.
  Another repository of the project can be added later.
- A workspace exists with no session, and opening it starts one.
- Its sessions belong to the feature [`sessions`](sessions.md), and neither feature names the other.
- A workspace has one worktree for each repository, which may carry a stack, and review reads every layer of it from git.
- A machine never appears in a name.
- No worktree is adopted by itself, and adopting one takes a name.
- A project has a directory on each machine, and everything below it is that project's.
- The folders below it group its workspaces, and are part of their address.
- The hub keeps how the tabs of a workspace are laid out, and every HQ shows the same.

Open:

- [What picks the machine for `anywhere`.](../open-questions.md#what-picks-the-machine)
- [What is assumed of projects.](../open-questions.md#what-is-assumed-of-projects)
- [The instructions of the repositories, where an agent starts.](../open-questions.md#the-instructions-of-the-repositories)
- [The name of a workspace across hubs.](../open-questions.md#the-name-of-a-workspace-across-hubs)
