# Orchestration

Orchestration is how work is broken into tasks, handed to workers, followed and closed.
A coordinator splits an objective into tasks that depend on each other, dispatches each to a worker in a workspace of its own, and is woken when a worker reports.
I give the verdict on what a worker made, in komrade's own [review](reviewing.md#reviews), and that verdict closes the task or sends it back.

Its four parts are the [mission](#mission), the task, the dispatch and the gate.

This document says what each part is, the rules that hold them together, and the board that shows them.
Every message it speaks of is a message of the [Walkie Talkie](walkie-talkie.md).

## The parts

```mermaid
flowchart LR
  F["Factory<br/>komrade"] -->|its board| M["Mission<br/>an objective"]
  M --> T1["Task<br/>a brief"]
  M --> T2["Task"]
  T1 -->|depends on| T2
  T2 --> D["Dispatch<br/>one attempt"]
  D --> S["Worker session<br/>claude@komrade/inbox-search"]
  S --> W["Workspace<br/>komrade/inbox-search"]
  W --> C["Change<br/>one per branch and repository"]
  C -->|my verdict| T2
  G["Gate<br/>waits for me"] -.->|blocks| T1
```

All of it is the state of one factory, and its [hub](fleet.md#hub) is its one writer.
The hub hands out the ID of every mission, task, dispatch and gate.
*Assumed*: it draws it, as `mis-`, `task-`, `dis-` or `gate-` and 16 characters of `a-z` and `0-9`, and I am shown the first eight.

## Mission

A mission is an objective that groups tasks.

| Field | Meaning | Example |
|---|---|---|
| ID | A `MissionId`, from the hub. | `mis-3c1d9x7a…` |
| Factory | The factory it belongs to. | `komrade` |
| Objective | One line that says what is wanted, *assumed*: of 200 characters at most. | `Search in the inbox` |
| Coordinator | Who coordinates it: me, or a session. *Assumed*: a session is kept by its ID, because its address changes with its name, and the address is only shown. | `yuri`, `claude@komrade/hq-search`, `tom` |
| Workspace | Where its workers are shown: the coordinator's workspace, when it has one. | `komrade/hq-search` |
| State | Open, or closed. | |
| Tasks | Its [tasks](#task). | |

- **A mission is the inbox of its coordinator.**
  A `done` or an `escalation` about one of its dispatches is sent to its coordinator.
- **A mission is closed by its coordinator, or by me.**
  *Assumed*: not while one of its tasks is worked on.
  A closed mission keeps its tasks as they were, and none of them is dispatched again.
- *Assumed*: **only its coordinator and I add a task to it, or give one up.**
- **A mission can be handed over**, to another session or to me, by its coordinator or by me.
  A worker that starts from then on is shown in the workspace of the new coordinator.
  *Assumed*: those that are at work already stay where they are shown.
  A session that ended coordinates nothing any more, so I take the mission from it.
- **A mission belongs to one factory.**
  This is proposed: see [a mission belongs to one factory](../open-questions.md#a-mission-belongs-to-one-factory).
  Its tasks may be in several projects of that factory.
- **A task made on the board with no mission gets one of its own**, with the task's brief as its objective.
- The name is proposed: see [the name of a mission](../open-questions.md#the-name-of-a-mission).
  The usual word for it, run, already names one life of a daemon in the [control plane](../architecture/control-plane.md).

## Task

A task is a brief with dependencies and a status.

| Field | Meaning |
|---|---|
| ID | A `TaskId`, from the hub. |
| Mission | The mission it belongs to. |
| Project | *Assumed*: the [project](workspaces.md#project) its work is in, one of its factory. A dispatch makes its workspace there. |
| Brief | What the worker is to do: the target, the change, the limits, what it may edit, and what proves that it is done. |
| Dependencies | The tasks of the same mission that must be done first. |
| Status | See below. |
| Dispatches | Its [dispatches](#dispatch), one for each attempt. |
| Workspace | The workspace its work is in, once a dispatch made one. |
| Source | Local, or the issue of a tracker it is linked to: see [where a task comes from](#where-a-task-comes-from). |

- **A brief stands alone.**
  *Assumed*: it has 64 KiB at most.
  A worker gets the brief and nothing of the coordinator's context, so the brief says everything.
- **Dependencies stay inside one mission, and have no cycle.**
  *Assumed*: a task depends only on tasks that were in the mission before it, and that never changes.
- **A task whose dependencies are all done is ready.**
  That is an event of orchestration, `TaskReady`, which a [Komrade's trigger](komrades.md#triggers) can wake on.
- **A task that is done unblocks its dependents, whatever its report says.**
  A worker that ran the tests and found bugs succeeded, and says so in its report.
  A coordinator that wants a later task to start only on a good result dispatches it itself, after reading the report.

| Status | Meaning | Board column |
|---|---|---|
| `pending` | A dependency is not done yet. | Backlog |
| `ready` | Nothing it depends on is open, and no dispatch is open. | Ready |
| `working` | One dispatch is open. | Working |
| `review` | Its worker reported done, and its changes wait for my verdict. | Review |
| `done` | I approved each of its changes, or it reported done with no change. | Done |
| `failed` | The breaker tripped, or its coordinator or I gave it up. | Failed |

*Assumed*: a task can be given up while it is pending too, and what depends on it then waits until I open it again.

```mermaid
stateDiagram-v2
  [*] --> pending: made with open dependencies
  [*] --> ready: made with none
  pending --> ready: the last dependency is done
  ready --> working: dispatched
  working --> review: done, with changes
  working --> done: done, with no change
  working --> ready: the attempt failed, under three
  working --> ready: stopped, which does not count
  working --> failed: the third attempt failed
  review --> done: I approve every change
  review --> working: I request changes
  pending --> failed: given up
  ready --> failed: given up
  failed --> ready: I reopen it
  failed --> pending: I reopen it, with open dependencies
  done --> [*]
  failed --> [*]
```

A [gate](#gate) blocks a task where it is: the task keeps its status, and moves on only once the gate is resolved.

## Where a task comes from

A task is local, or linked to an issue of a tracker, such as Linear or GitHub Issues.

- **A task is always komrade's own.**
  It lives at the hub of its factory and needs nothing outside it, so the board works without the internet.
  A task that is linked to nothing is a local task.
- **A task may be linked to an issue of a tracker.**
  It then carries the tracker, the issue's key, its title and its URL: `Linear`, `KOM-142`.
  `komrade task create --from <issue>` makes a task from an issue.
- **A tracker is an optional source behind an adapter**, as a [forge](changes.md#forges) is for pull requests.
  `Tracker` is a contract of orchestration, and an adapter fills it.
  Orchestration names no tracker in its own words.
- **An adapter states the issues that concern a factory.**
  The factory names what concerns it in the tracker: a team, a label, or a project of that tracker.
  How such an issue finds its project of komrade is settled with [step D7](../plan.md#d7-tasks-from-a-tracker).
  Each issue becomes a task in the backlog, once.
- **What flows back is small, and optional.**
  The state of the task (started, in review, done) and a link to its pull request reach the issue as its state or as a comment.
- **komrade is the source of truth for the work, and the tracker for the wording of the issue.**
- **A Komrade may have a trigger on it**, such as "an issue was assigned in Linear": see [triggers](komrades.md#triggers).

| Tracker | Adapter |
|---|---|
| Linear | `komrade_orchestration_linear` |
| GitHub Issues | `komrade_orchestration_github`, through `komrade_github` |

Trackers come later, as [step D7](../plan.md#d7-tasks-from-a-tracker), after the board works with local tasks.

## Dispatch

A dispatch is one attempt at a task, by one worker session in one workspace.

| Field | Meaning |
|---|---|
| ID | A `DispatchId`, from the hub. |
| Task | The task it is an attempt at. |
| Attempt | Its number within the task: 1, 2, 3. |
| Worker | The address of the worker's session. |
| Workspace | The workspace it works in. |
| Brief | What the worker was handed: the [worker's rules](#the-worker), the IDs of its task and dispatch, and the task's brief, or my review on a [second round](#review-closes-the-loop). |
| Status | `starting`, `working`, `done`, `failed` or `stopped`. |
| Report | The payload of its `done`: the outcome, the files it changed, the path of a report. |

- **A task has one open dispatch at most.**
- **A dispatch is `starting` until its agent runs.**
  The hub places its workspace, the machine makes it, and the agent starts with its brief.
- **Only its own worker closes a dispatch with `done`.**
  A `done` names the task and the dispatch, and comes from the session the dispatch names.
  A `done` from anyone else, or about a dispatch that is closed, is kept as a message and changes nothing.
- **A `done` with the outcome `failed` fails the dispatch.**
  `failed` means that the worker could not do the task, such as having no access to a repository.
- **The worker's process is not the dispatch.**
  Whether its session lives, and what its agent does, is the [status](sessions.md#status) that `sessions` states.
  A dispatch is open until it is reported, failed or stopped, whatever its session does.

### Attempts and the breaker

- **A failed dispatch is one failed attempt.**
  A dispatch fails when its worker reports `failed`, when its agent never started, and when its coordinator or I stop it as failed.
  *Assumed*: they can also stop it without saying that it failed, and that does not count.
- **A failed attempt sends the task back to `ready`.**
  Whoever works the board dispatches it again: a retry, which is a new dispatch of the same task.
  A retry starts in the same workspace, unless the coordinator names another one.
- **The third failed attempt in a row trips the breaker.**
  The task fails, and nothing dispatches it again by itself.
- **Only I reopen a task that the breaker stopped.**
  Its count starts again at zero, and its failed dispatches stay in its history.
  A coordinator never works around the breaker with a new task or a new mission.
- **A round of changes that I requested is not a failure.**
  It is a new dispatch, and the count does not move.

## The worker

A worker is the agent in the session of a dispatch.
It is an agent CLI, a model and a brief, and nothing else: komrade has no role and no agent definition.

The brief that komrade hands a worker starts with its rules.

- **It is a dispatched worker, and the coordinator cannot see its terminal.**
  Everything the coordinator learns comes from the worker's mail.
- **It does this task, itself.**
  It starts no subagents and no other workers, unless the brief asks for them.
- **It asks its coordinator with `komrade radio send`, and works on meanwhile.**
  A question is a note, which [wakes nobody](walkie-talkie.md#who-is-woken): a coordinator that is idle reads it in its next turn.
  It never asks in a dialog of its own terminal, which nobody who could answer sees.
- **When it cannot go on without its coordinator, it sends one `escalation`, and then ends its turn.**
  It says what the coordinator must do or answer first, and wakes it.
  komrade wakes the worker with the reply.
- **It sends exactly one `done`.**
  The body is three sentences: what it did, what it found, what is left.
  The outcome is `succeeded` when it finished, even when the results are bad, and `failed` only when it could not finish.
- **When its work waits on CI or a review, it reports done now**, and says what is still pending.
- **It sends no progress mail, no acknowledgements and no thanks**, unless the brief asks for progress.
- **After its `done` it goes idle, and does not poll.**
  More work arrives as a new dispatch, with a new brief, in the same session.

## The coordinator

A coordinator is whoever coordinates a mission: me, a session, or a [Komrade](komrades.md).

- **It makes the mission and its tasks**, and dispatches what is ready.
- **It dispatches, and then ends its turn.**
  It is [woken by mail](walkie-talkie.md#who-is-woken): by an `escalation`, and by a `done` that replies to its own message.
  A question of a worker that goes on meanwhile wakes it not, and is there when it is woken.
- **It never polls, and never steers through a worker's terminal.**
  It talks to a worker by mail, and reads what a worker did from its report and its change.

When it is woken, it acts on everything its mail holds, and nothing else:

1. It answers each question that follows from the mission and from what I said, and asks me the rest.
2. It reads each `done`, and dispatches the tasks that became ready.
3. It acts on each `escalation`: it answers, retries, stops the dispatch, or tells me.
4. When every task is settled, it tells me, per task: the outcome, the evidence, and what still blocks.
5. It ends its turn.

When I coordinate, HQ is my coordinator's view: the [board](#the-board), and what waits for me.

## Supervision

komrade watches every open dispatch, and tells the coordinator when a worker stopped without reporting.

- **A turn that ended while the dispatch is open, with no `done`, is escalated.**
  komrade sends the coordinator an `escalation` from the hub, with the task, the dispatch and a stop reason.
  The dispatch stays open: the coordinator decides.
- **Each stop is escalated once.**
  A worker that is woken and stops again is escalated again.

| Stop reason | What komrade saw |
|---|---|
| Finished without reporting | Its turn ended normally, and it sent no `done` and no `escalation`. |
| Needs input | Its turn ended on a question in its own terminal. |
| Waiting on a permission | Its agent asks for a permission, and nobody granted it. |
| Errored | Its turn ended on an error of its agent CLI. |
| Usage limit | Its agent CLI hit the limit of its plan. |
| Exited | Its agent exited, and its session is at the shell prompt. |
| Lost | Its session is gone. |
| Never ready | Its agent did not start. |

- **Silence proves nothing.**
  A worker that says nothing for an hour may be running a long build.
  There is no heartbeat and no timeout, and no dispatch fails because time passed.
- **A machine that does not answer proves nothing either.**
  Its sessions may still run in tmux.
  The dispatch stays open, and the coordinator is told that its worker cannot be seen, with since when.
- **What komrade sees comes from the agent's hooks**, or from its terminal for an agent CLI that has none: see [status](../architecture/agents.md#status).

## Gate

A gate is a decision that waits for a human.

| Field | Meaning |
|---|---|
| ID | A `GateId`, from the hub. |
| Task | The task it blocks. |
| Question | What is to be decided. |
| Options | The answers it offers, when it offers some. |
| Asked by | The address that opened it. |
| State | `pending` or `resolved`. |
| Resolution | The answer, and who gave it. |

- **Anyone can open a gate, and only a human resolves it.**
  A coordinator or a worker opens one; I resolve it, from HQ or with `komrade gate resolve`.
  A Komrade never resolves a gate.
- **A pending gate waits for me**, in [`Inbox`](hq.md#the-inbox-is-a-filter) of HQ and on its [Questions](hq.md#the-screen-of-the-questions).
- **Resolving it wakes whoever opened it**, with the resolution as a message.
- **A gate waits until it is resolved.**
  It has no deadline.

A gate differs from a question to me: a question comes with [`komrade ask`](questions.md) and blocks nobody but its asker, and a gate blocks a task on the board, where everyone sees it.

## The board

The board of a factory is its tasks, in columns.
It is the live state of the feature `orchestration`, a [subject](../architecture/control-plane.md) for each factory.

| Column | Holds | A card moves in when |
|---|---|---|
| Backlog | `pending` tasks. | It is made with an open dependency. |
| Ready | `ready` tasks. | Its last dependency is done, an attempt failed under three, or I reopen it. |
| Working | `working` tasks, with the worker's status. | It is dispatched, or I request changes. |
| Review | `review` tasks, with their changes. | Its worker reports done, and its workspace has a change. |
| Done | `done` tasks. | I approve every change, or it reports done with none. |
| Failed | `failed` tasks. | The breaker trips, or it is given up. |

- **A card is a task.**
  It shows its brief's first line, its mission, its project, its worker and that worker's status, its changes, and a gate that blocks it.
- **A card moves by what happens, never by dragging.**
  The table above is every move.
  I act on a card instead: dispatch it, stop it, reopen it, give it up, resolve its gate, open its change.
- **The board spans the missions and the projects of its factory.**
  It can be filtered by mission and by project.

### Who works a board

A factory has one setting for it: who works its board.

| The setting | What happens to a task that becomes ready |
|---|---|
| Nobody, the default | It waits in Ready, until I or a session dispatch it. |
| A Komrade of the factory, `yuri` | `yuri` is woken with it, and dispatches it. |

- **A factory orchestrates by itself only when it names a Komrade.**
  Not every factory orchestrates.
- **The setting is the factory's, in the [fleet directory](fleet.md#the-fleet-directory).**
- **Whoever works the board, anyone can still coordinate a mission in it.**
  The setting only says who is woken when a task becomes ready with nobody to dispatch it.
  A mission's own coordinator dispatches its tasks first.

## Review closes the loop

A task whose worker is done waits in review, until I give a verdict on what it made.

```mermaid
flowchart LR
  R["Task ready"] --> D["Dispatch"]
  D --> W["Worker works<br/>in its workspace"]
  W -->|done| V["Review<br/>the task's changes"]
  W -->|failed, under three| R
  W -->|third failure| X["Failed"]
  V -->|I approve every change| DONE["Done<br/>dependents become ready"]
  V -->|I request changes| D2["Dispatch again<br/>my review as the brief"]
  D2 --> W
  DONE -->|TaskReady| R
```

- **The verdicts are review's events.**
  Review states `ChangeReviewed` about one change, with my verdict: see [reviews](reviewing.md#reviews).
  The [routing of the host](../architecture/events.md) hands it to orchestration as an input.
  Review knows nothing of tasks.
- **A change leads to its task through its workspace.**
  A change is joined to a workspace by its repository and its branch, and the workspace names the dispatch that made it.
- **A task can have several changes.**
  Its workspace has one for each branch of its stack, and one for each repository it touches.
  The task is done when the last verdict on each of them is an approval.
- **Changes requested starts a new dispatch, in the same workspace.**
  Its brief is my review: the comments, their files, lines and suggestions.
  It goes to the worker's session when it is still there, and to a new session in that workspace otherwise.
- **A comment decides nothing.**
  A review with the verdict comment leaves the task in review.
- **A task with no change needs no verdict.**
  A worker that researched and wrote a report finishes its task with its `done`.

## Where a worker runs

- **A dispatch makes a workspace of its own, a child of the mission's workspace.**
  It is in the project of the task.
  Its name comes from the task, and is unique in its project, as every [workspace's](workspaces.md#workspace) is.
  The hub places it like any workspace: `anywhere`, unless the coordinator names a machine or a label.
- **It is shown under the workspace of its mission**, or under the Komrade that coordinates, in HQ and in the picker.
  A mission that I coordinate from HQ has no workspace, and its workers are shown at the top of their project.
- **A coordinator can name an existing workspace instead.**
  Its own, for a small task, or the workspace of a task whose changes I requested.
  Two workers that edit the same files never share one.
- **A workspace that a dispatch made stays after the task is done**, until it is archived or removed as any workspace is.

## What this replaces

| Before | Now |
|---|---|
| Issues, the backlog of a factory | Tasks, on the board of a factory. |
| Workflows and their phases | Dependencies between tasks, and review. |
| The orchestrator, which moved an issue from phase to phase | A coordinator, woken by mail, and the setting of who works a board. |
| Agent definitions, with a role and a list of skills | A worker: an agent CLI, a model and a brief. |
| Counters that numbered issues | IDs that the hub hands out. |
| The separate idea of a factory | The [factory](workspaces.md#factory), which has projects and Komrades. |

The crates of the old factory leave with the plan: see [phase D](../plan.md).

## What is left out for now

- **A mission across factories.**
  A coordinator holds one mission in each.
- **Priorities between missions**, and between the tasks of one.
  A coordinator dispatches in the order it chooses.
- **Budgets**: no limit of tokens, time or money per task or mission.
- **Groups of workers in an address**, such as `@all`.
  A message to several workers is one message to each.
- **Editing an issue's text from komrade.**
  A linked task takes the issue's wording, and komrade sends back only the state of the task and a link to its pull request.

## Aggregates

A store works on a whole root, as everywhere in komrade: see [changes](changes.md#aggregates).
Both roots are kept at the hub of their factory, in its [archive](reviewing.md#the-archive).

### Mission

| | |
|---|---|
| **Root** | `Mission` |
| **Identifier** | Its `MissionId`, within its factory. |
| **Entities** | `Task`, by its `TaskId`, and each task's `Dispatch`es, by their `DispatchId`. |
| **Value objects** | The objective, the coordinator (me, or a session by its `SessionId` with its workspace), a brief, a task's `ProjectName`, the dependencies, a task's status, its source (local, or a tracker, an issue's key, title and URL), a dispatch's attempt, status and report, the outcome. |
| **Store** | `MissionStore`: load every open root of a factory, load one, save one, remove one. |

Invariants:

- The dependencies of a task are tasks of the same mission, and have no cycle.
- The project of a task is one of its factory.
- A task is `ready` only when every task it depends on is `done`.
- A task has one open dispatch at most, and is `working` exactly while it has one.
- Only the worker of a dispatch closes it with `done`, and a closed dispatch never opens again.
- A task fails at the third failed attempt in a row, and only a reopening by me makes it `ready` again.
- A closed mission dispatches nothing.
- An issue of a tracker is linked to one task at most.

### Gate

| | |
|---|---|
| **Root** | `Gate` |
| **Identifier** | Its `GateId`, within its factory. |
| **Entities** | None. |
| **Value objects** | The question, the options, who asked, the resolution and who gave it. |
| **Store** | `GateStore`: load every pending root, save one, remove one. |

Invariants:

- A gate blocks one task, of its own factory.
- A gate is resolved once, by a human, and never changes after.

A gate is a root of its own because I resolve it from HQ, apart from everything a coordinator does to the mission.

### What is no aggregate

| Thing | Why |
|---|---|
| The board | It is a view of the tasks of a factory, worked out from its missions and gates. |
| A worker | It is a [session](sessions.md#session) with an agent, in a workspace, with a dispatch that names it. |
| A stop reason | It is read from the status of the worker's session, and sent as an escalation. |
| A verdict | It is review's, and reaches orchestration as an input. |

## Decided and open

Decided:

- Full orchestration: missions, tasks, dispatches and gates, with mail as the Walkie Talkie.
- The board of a factory is its tasks, and replaces issues, workflows and the orchestrator.
- A factory orchestrates by itself only when it names one of its Komrades to work its board.
- A task whose worker is done waits in review until I give a verdict in komrade's own review.
  Approved completes it, and changes requested dispatches it again with my review as the brief.
- A worker is an agent CLI, a model and a brief, and there are no agent definitions.
- The hub of a factory keeps its missions, tasks and dispatches, and is their one writer.

Open:

- Proposed: [the name of a mission](../open-questions.md#the-name-of-a-mission).
- Proposed: [a mission belongs to one factory](../open-questions.md#a-mission-belongs-to-one-factory).
