# Factories

A factory is the part of komrade that turns work orders into changes by itself.
There can be several.
They come later.

This document says what a factory is at the level of the [town plan](../townplan/README.md): its concepts, and where it touches the districts that exist.
It does not design a factory.

## The model

| In a factory | Is |
|---|---|
| **Issues** | The backlog: the work orders. |
| **Workflows** and the **orchestrator** | The production lines: the phases an issue goes through, and what moves it from one to the next. |
| **Agents** | The workers. Each works in a session. |
| **Reviews** | Quality control. |

Reviews are not a factory's.
They belong to [review](reviewing.md#reviews), which works with no factory at all: I review what a session changed whether an issue started that session or I did.

## Several factories

- **A factory has a name**, and is defined on the daemon that hosts it.
  It says there which repositories it works on, by their remotes.
- **Each factory has its own issues, its own workflows, its own orchestrator and its own agents.**
  Two factories share none of them.
- **A factory runs on one machine.**
  Several factories can run on one machine, or each on its own.
  A factory on a machine that stays on lets a laptop sleep while agents work.
- **A change belongs to one factory at most**, through its issue.
  The changes of sessions I started myself belong to none.

## The chain

```mermaid
flowchart LR
  I["Issue<br/>a work order of one factory"] -->|its orchestrator starts| S["Session<br/>an agent at work"]
  S -->|works on a branch| C["Change<br/>what the session changed"]
  C -->|I look at it and write| R["Review<br/>QA on one change"]
  R -.->|a verdict, to the factory of the change| I
```

- **An orchestrator starts an agent in a session, on a branch.**
  It does so through the fleet, as anyone starts a session.
  The branch is named after the issue, as komrade names a session's branch today.
- **That branch is a change.**
  Review lists it like every other change, from the checkout of the session, and knows nothing of the issue or the factory behind it.
- **One issue can produce several changes**, such as a stack.
  A change belongs to one issue at most.
- **A review is about one change.**
  It never names an issue or a factory.
- **A factory owns the link between its issues and their changes.**
  It started the sessions, so it knows which branch came from which issue.
  Nothing outside the factory keeps that link.

## What a verdict does

Review states the verdict of a finished review as an [event](../architecture/events.md#verdicts) about one change.
The verdict goes to the factory that owns the change, and to nobody when no factory does.

| Review says | The factory of the change |
|---|---|
| Changes requested | Sends the work back to the agent, with my review: the rework loop. |
| Approved | Notes it. When every change of the issue is approved, the line moves on. |

What "moves on" means is a matter of the workflow, and of a factory's own design.

- **Review does not pick the factory.**
  A verdict names a change.
  Each factory says which changes are its own, and the daemon hands a verdict to the factory that claimed its change.
- **A factory can be on another machine than the one I review on.**
  Its machine says, with what it reports, which changes its factories own.
  The daemon I review on hands that machine the verdicts of those changes, with the review itself, and hands one over again until the machine says it has it.
  A verdict is a finished review, which is kept, so it can always be handed over again.
  See [verdicts on another machine](../architecture/events.md#verdicts-on-another-machine).

## Where things live

Every daemon has one [workspace](reviewing.md#the-workspace), and each thing is kept by the daemon that makes it.

| Thing | Lives in the workspace of |
|---|---|
| The issues and counters of a factory | The daemon that hosts the factory. |
| My reviews and my marks, of every change | The daemon I review on: the one the app talks to. |

- **My reviews are in one place, whoever owns the change.**
  A review of a change of factory A, one of factory B and one of a session I started are all kept where I wrote them.
  Review then never has to know which factory a change belongs to, and I can review with no factory reachable.
- **A factory gets what it needs handed to it.**
  The verdict arrives with the review, so the factory can send the work back to its agent without asking the machine I sat at.
- **Two factories on two machines are two workspaces**, each with its own issues.

This is a recommendation, and it differs from "reviews belong where the factory runs", which was said with one factory in mind: see [open questions](../open-questions.md#where-reviews-live-with-several-factories).

## What this leaves out

A factory's own design is not here: what an issue holds, how a workflow is written, how an orchestrator decides, how a factory is configured, and its crates.
The crates that exist for it [wait](../README.md#future-the-agent-software-factory), no step of [the plan](../plan.md) builds it, and nothing of the three milestones depends on it.

Open:

- [Where reviews live with several factories.](../open-questions.md#where-reviews-live-with-several-factories)
- [Events across machines.](../open-questions.md#events-across-machines)
- [Whether one review can cover a whole issue or stack.](../open-questions.md#one-review-for-a-whole-issue-or-stack)
