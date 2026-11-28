# Factory

The factory is the part of komrade that turns work orders into changes by itself.
It comes later.
This document says what it is at the level of the [town plan](../townplan/README.md): its concepts, and where it touches the districts that exist.
It does not design the factory.

## The model

| In the factory | Is |
|---|---|
| **Issues** | The backlog: the work orders. |
| **Workflows** and the **orchestrator** | The production lines: the phases an issue goes through, and what moves it from one to the next. |
| **Agents** | The workers. Each works in a session. |
| **Reviews** | Quality control. |

Reviews are not the factory's.
They belong to [review](reviewing.md#reviews), which works with no factory at all: I review what a session changed whether an issue started that session or I did.

## The chain

```mermaid
flowchart LR
  I["Issue<br/>a work order"] -->|the orchestrator starts| S["Session<br/>an agent at work"]
  S -->|works on a branch| C["Change<br/>what the session changed"]
  C -->|I look at it and write| R["Review<br/>QA on one change"]
  R -.->|a verdict, as an event| I
```

- **The orchestrator starts an agent in a session, on a branch.**
  It does so through the fleet, as anyone starts a session.
  The branch is named after the issue, as komrade names a session's branch today.
- **That branch is a change.**
  Review lists it like every other change, from the checkout of the session, and knows nothing of the issue behind it.
- **One issue can produce several changes**, such as a stack.
  A change belongs to one issue at most, and many changes belong to none: the ones of sessions I started myself.
- **A review is about one change.**
  It never names an issue.
- **The factory owns the link between an issue and its changes.**
  It started the sessions, so it knows which branch came from which issue.
  Nothing outside the factory keeps that link.

## What a verdict does

Review states the verdict of a finished review as an [event](../architecture/events.md#verdicts) about one change.
The factory hears it, and finds the issue of that change in its own link.

| Review says | The factory |
|---|---|
| Changes requested | Sends the work back to the agent, with my review: the rework loop. |
| Approved | Notes it. When every change of the issue is approved, the line moves on. |

What "moves on" means is a matter of the workflow, and of the factory's own design.

## Where it runs

The factory and its orchestrator run on one machine that I choose, so that a laptop can sleep while agents work.
Issues and reviews live there, in one [workspace](reviewing.md#the-workspace): the factory's stores of issues and counters become stores of the same context that holds the reviews.
Until there is a factory, that workspace is with the daemon the app talks to.

## What this leaves out

The factory's own design is not here: what an issue holds, how a workflow is written, how the orchestrator decides, and its crates.
The crates that exist for it [wait](../README.md#future-the-agent-software-factory), no step of [the plan](../plan.md) builds it, and nothing of the three milestones depends on it.

Open:

- [Whether one review can cover a whole issue or stack.](../open-questions.md#one-review-for-a-whole-issue-or-stack)
- [Where the workspace is in a fleet.](../open-questions.md#where-the-workspace-is-in-a-fleet)
