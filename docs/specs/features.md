# Features

What komrade does, in the words of whoever uses it.
Each feature says what I can do with it, where it stands, and where its design is.
The [plan](plan.md) says in which order they are built, and [the main screen](hq-main-screen.html) shows how HQ looks.

| State | Means |
|---|---|
| Built | It works today. |
| Phase A to F | The [phase](plan.md#phases) that builds it. |
| Review track | A step of [the review track](plan.md#the-review-track). |

## Overview

| Feature | In one line | State |
|---|---|---|
| [Workspaces](#workspaces) | A directory for one piece of work, with the right branches checked out, on a machine I need not name. | Phase A |
| [Several repositories](#several-repositories) | One workspace over every repository a project has. | Phase A |
| [Sessions and agents](#sessions-and-agents) | Terminals in a workspace or in any directory, kept alive by tmux, with or without an agent in them. | Built, reshaped in phase A |
| [A terminal in HQ](#a-terminal-in-hq) | Every session as a tab of the app, next to its changes. | Phase A |
| [Status](#status) | What each agent is doing, and what needs me. | Phase B |
| [The inbox](#the-inbox) | One list of everything, or of one factory: project, workspace, sessions, and what of it needs me. | Built, reshaped in phase A |
| [Changes and review](#changes-and-review) | What a workspace changed, from git, and what I say about it. | The diff is built. Reviews: review track |
| [The Walkie Talkie](#the-walkie-talkie) | Mail between agents, Komrades and me. | Phase B |
| [Orchestration and the board](#orchestration-and-the-board) | Tasks, workers for them, and a board of a factory's work. | Phase D |
| [Komrades](#komrades) | A few named agents with a memory, which wake by themselves. | Phase E |
| [The journal](#the-journal) | What happened, with who did it. | Phase C |
| [The fleet](#the-fleet) | My machines as one place to work. | Pairing is built. Phase F |
| [Without the internet](#without-the-internet) | Everything works on my own machines and network. | Holds today |
| [The picker, the CLI and the menu bar item](#the-picker-the-cli-and-the-menu-bar-item) | The same things from a terminal. | Built, rebuilt in phase A |

## Workspaces

A workspace is where one piece of work happens: `komrade/fix-inbox`.

- I start one from a name, an issue, a pull request or a branch in a project, and get a directory with a branch checked out and a first session in it.
- komrade names it, and never hands that name out again.
- I say nothing about where it runs, or I name a machine.
- A project is a directory I select, or a new one, and the folders below it group its workspaces: `platform/0.19/main`.
- A worktree that I made by hand below it is found and listed as discovered, and I adopt it with one action, under a name I choose.
- A workspace can be stacked on another one, and it can carry a stack of branches itself.
- I archive one to free its directory and keep its branches, and I remove one when its work is merged or abandoned.
  Removing refuses when work would be lost.

Design: [workspaces](domains/workspaces.md).

## Several repositories

A project has one repository or several.

- A workspace of a project with several holds a worktree of each repository it touches, under one directory, on one branch name.
- An agent in it changes them together, and each repository gets its own pull request.
- I select a project and no repository: the project says which ones a new workspace takes, and another one can join later, by me or by the agent in it.

Design: [several repositories](domains/workspaces.md#several-repositories).

## Sessions and agents

A session is a terminal, and an agent is what may run in it.

- A workspace has no session, one, or several.
- A session can also run in a plain directory, outside every workspace: a free session.
  Nobody can write to it, and it is listed apart.
- A session is a tmux session with my shell, so it stays alive when I close everything, and I reach it with plain tmux too.
- I start an agent in a session, with a model and a brief: Claude Code, the one agent CLI that komrade knows.
- A session with no agent is a terminal of my own, for `cargo`, `git` and a dev server, next to the agents.
- When an agent exits, its session stays, and I can start the agent again where it left off.

Design: [sessions](domains/sessions.md), [agents, hooks and status](architecture/agents.md).

## A terminal in HQ

- The sessions of the workspace I open are tabs in HQ, and its changes are a tab next to them.
- I drag a tab to put two next to each other.
- I type in them as in any terminal, and one key gives the keys back to the app.
- Closing a tab ends its session, and asks first when something runs in it. One that komrade did not start goes on.
- A session on another machine is the same tab.
- Quitting HQ ends nothing.

Design: [a terminal in HQ](architecture/fleet.md#a-terminal-in-hq), [HQ](domains/hq.md).

## Status

- Every session with an agent shows what the agent is doing: working, blocked on a permission, waiting for me, failed, done, idle.
- It comes from the agent's own hooks, which komrade installs for the sessions it starts, and my own settings are not touched.
- A workspace shows the roll-up of its sessions, and the inbox is sorted by it: what needs me first.

Design: [status](domains/sessions.md#status), [agents, hooks and status](architecture/agents.md).

## The inbox

- One list in HQ's sidebar: a heading for each project and folder, and a card for each workspace, with its stack and its sessions.
- `Inbox` keeps what needs me: unread changes, failed checks, sessions that wait for me, and later questions and gates.
- Each workspace shows its pull request, its checks, and whether it has something I have not read.
- Machines are hidden, or I group by machine, as I choose.
- I search it by words in any order.

Design: [the inbox](domains/changes.md#inbox), [HQ](domains/hq.md).

## Changes and review

- I read what a workspace changed as a diff, file by file, from git, also without the internet.
- A stack is reviewed layer by layer.
- komrade marks what I read, and shows what is new since my last look.
- I comment on lines, suggest changes, and give a verdict.
  komrade keeps my reviews, and none is ever posted to a forge.
- A review reaches the agent that wrote the code as mail, and a verdict moves its task on the board.
- I merge a pull request through its forge.

Design: [changes](domains/changes.md), [reviewing](domains/reviewing.md).

## The Walkie Talkie

- Agents, Komrades and I write to each other by address: `yuri`, `claude@komrade/fix-inbox`, `tom`.
- A message is a note, a report that something is done, or an escalation.
- A thread is a safehouse.
- What an agent asks me is no mail: it waits in HQ until I answer it.
  That is a list, Questions, and comes one by one in the Briefing.
- Mail is kept before it is delivered, so nothing is lost when an agent is busy or a machine is off.
- An agent gets its mail without my typing anything, and nothing is ever typed into a terminal of my own.
- It crosses my machines over komrade's own mesh, so I need no remote control of an agent CLI to reach a session on another machine.

Design: [the Walkie Talkie](domains/walkie-talkie.md), [the Hotline and the Briefing](domains/hq.md#the-hotline-and-the-briefing), [addresses](architecture/addresses.md).

## Orchestration and the board

- An objective is a mission, broken into tasks that depend on each other.
- A task is handed to a worker: an agent in a workspace of its own.
  That is a dispatch.
- A worker asks when it needs an answer and reports once when it is done.
  A worker that stops without reporting is brought to its coordinator, and to me when nobody else can decide.
- A task that failed is tried again, three times at most.
- A gate is a decision that waits for me.
- A factory's tasks show as a board: backlog, ready, working, review, done, failed.
- A task is komrade's own, and may be linked to an issue in Linear or on GitHub.
- A factory orchestrates only when I say so: I can always start my own workspaces in it.

Design: [orchestration](domains/orchestration.md).

## Komrades

- A Komrade is a named agent that persists: `yuri`.
  It has a home with its memory, and belongs to one factory, on whose projects it works.
- It wakes on mail, on a schedule, or when something happens: a task became ready, a pull request opened.
- It coordinates missions, starts workers, and answers their questions.
- I let one work the board of a factory, and that factory then runs by itself until something needs me.

Design: [Komrades](domains/komrades.md).

## The journal

- A live list of what komrade, every agent and I did, with who did it and on which machine.
- It is kept, so I can read what happened while I was away.
- It answers how often a forge was asked and what that cost.
- A Komrade's trigger is a filter on it.

Design: [the journal](domains/journal.md).

## The fleet

- I pair a machine once, and it is part of the fleet.
- Work is placed where there is room, or where I say.
- A factory's state lives on one machine, its hub, so a factory on a machine that stays on works while my laptop sleeps.
- I attach to a session wherever it runs.
- I never type a machine's name unless I want to.

Design: [the fleet](domains/fleet.md), [the daemon, tmux and the mesh](architecture/fleet.md).

## Without the internet

- My machines and the network between them are enough: the mesh runs over my own relay.
- Every diff that was fetched, my marks, my reviews, the mail, the board and the journal need no forge.
- A forge adds pull requests and checks when it can be reached, and what it last said is shown with its age.

Design: [without the internet](architecture/README.md#without-the-internet).

## The picker, the CLI and the menu bar item

- `komrade pick` lists the same tree in the terminal, for a jump from inside tmux, and starts a session for a workspace that has none.
- Every feature has its commands: see [the CLI](cli.md).
- The menu bar item shows whether the daemon runs and whether something needs me.

## What komrade does not do

| Not | Why |
|---|---|
| Run agents in containers or on a cluster | tmux in a real worktree is the runtime, and I attach to it. |
| Post reviews to a forge | komrade is where reviews live. |
| Replace an issue tracker | A task can link to an issue, and the tracker keeps the issue. |
| Define agents by role and skill lists | A worker is an agent CLI, a model and a brief. Skills come from the repositories and from my setup. |
| Poll by the clock | A forge is asked when I look, and everything else is told. |
