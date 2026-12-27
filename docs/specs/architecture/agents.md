# Agents, hooks and status

*Target.* Nothing in this document is built yet; [the plan](../plan.md) builds it in phase B.

An agent is an agent CLI, such as Claude Code or Codex, with a model and a brief, running in a [session](../domains/sessions.md#session).
This document says how komrade starts one, how it learns what the agent is doing, how mail reaches it and leaves it, and how a request from a session proves which session it is.
The concepts are in [the sessions' domain](../domains/sessions.md#agent) and [the Walkie Talkie](../domains/walkie-talkie.md); where a session runs is in [the daemon, tmux and the mesh](fleet.md).
The feature `sessions` serves all of it: starting an agent, what a hook reports, and the status that follows.

## What an agent CLI is to komrade

An agent CLI is a program that komrade starts in a session, with a model and a brief.
komrade does not drive it: the agent works in its own terminal, and I can type into it as into any terminal.
What komrade adds is around it: hooks that tell komrade what the agent does, mail that reaches it, and one skill that teaches it komrade's CLI.

komrade knows each agent CLI as data, in `komrade_agents`, a sans-IO crate.
For each one it holds:

| What | For Claude Code |
|---|---|
| How it is started, with a model, a brief and a directory | `claude --model <model> --plugin-dir <komrade's plugin> <brief>` |
| How its hooks and the skill are installed for one session alone | `--plugin-dir`, with a plugin that holds komrade's hooks and its skill |
| Which hook events it has, and what each means for the status of a session | [The table under Status](#status) |
| What a hook may answer, at which event | Text for the model at a tool boundary, at the start of a session and when a prompt is submitted; holding a stop with a reason; waking an idle session; refusing a tool call with a reason |
| What it falls back to with no hook | The title of its terminal, the process in front |

- **An agent CLI is data, not code.**
  Adding one is adding its entry to `komrade_agents` and testing its hooks; nothing else in komrade changes.
- **There are no agent definitions.**
  A worker is an agent CLI, a model and a brief.
  Roles and lists of skills are gone; skills come from the repositories and from my own setup.

## Starting an agent

An agent is started in one of two ways, and only these two give it hooks, and the address of its session when the session has one.

- **As the first thing of a new session.**
  When a session is started with an agent, by me, by a coordinator or by a Komrade, the machine starts the tmux session with my shell, which runs the agent and then stays at its prompt.
  See [an agent inside the shell](fleet.md#an-agent-inside-the-shell).
- **With `komrade agent <cli>`, typed in a session that has none.**
  The CLI finds its session from tmux, asks its daemon for what the agent needs, and runs the agent in the foreground of my shell.
  `komrade agent claude --model opus "fix the inbox"` is the same as starting a session with that agent, in a session that already exists.

What komrade hands the agent, in both cases:

| What | How |
|---|---|
| Its address | `KOMRADE_ADDRESS` in its environment: `claude@komrade/fix-inbox`. A [free session](../domains/sessions.md#the-free-session) has none, and its agent gets no mail. |
| A token | `KOMRADE_TOKEN` in its environment. It proves which session asks; see [who asks](#who-asks). |
| Its hooks | Installed for that session alone. For Claude Code, the plugin that `--plugin-dir` names, whose hooks merge with my own. |
| komrade's one skill | In the same plugin. See [the skill](#the-skill). |
| Its brief | As the agent CLI takes a first prompt. A worker's brief starts with what [orchestration](../domains/orchestration.md) puts in front of it. |

- **My own settings are never edited.**
  `~/.claude/settings.json` and the configuration of any other agent CLI stay as I wrote them.
  An agent that I start by hand, outside komrade, has none of komrade's hooks.
- **A hook process inherits the agent's environment**, so `komrade hook` finds the address and the token there.
- **The agent's own session id is reported, never chosen.**
  Its first hook event says the id the agent CLI gave its conversation, which is what resuming needs.
  How a session is resumed is in [the sessions' domain](../domains/sessions.md#agent).

## `komrade hook`

Every hook of every agent CLI runs one command: `komrade hook <cli> <event>`.

1. It reads the event the agent CLI wrote on its standard input.
2. It sends it to the daemon of its machine, on the Unix socket, as an operation of the feature `sessions`, with the token from its environment.
   The actor of that operation is the session.
3. It prints what the daemon answers, in the form the agent CLI reads at that event, and exits as the daemon says.

- **The hook decides nothing.**
  What an event means and what to answer is decided in the daemon, by `komrade_agents` and by the features the event concerns.
  The hook is the same few lines for every agent CLI and every event.
- **A hook that cannot reach its daemon answers nothing.**
  It prints what lets the agent go on as if komrade were not there, and exits at once.
  The agent never waits on a daemon that is down; the session's status is then unknown until the next event that arrives.
- **A hook answers fast.**
  Every hook but the waiter answers within a second or two, because the agent waits for it.
  The waiter is the one hook that runs in the background: see [an idle agent](#how-mail-reaches-an-agent).
- **Every event is also a fact.**
  `komrade_agents` turns it into a status, and a change of status that matters becomes an entry of the [journal](../domains/journal.md), with the session's address as its actor.

## Status

The status of a session follows its agent: working, blocked, waiting, done, idle, and none while no agent runs.
What each means is in [the sessions' domain](../domains/sessions.md#status).
For Claude Code, the hook events set it so:

| Hook event | Status after it | Why |
|---|---|---|
| `SessionStart` | idle | The agent started, or resumed, and has no turn yet. |
| `UserPromptSubmit` | working | A turn began. |
| `PreToolUse` | working | A tool is about to run. |
| `PreToolUse` of its tool that asks me a question | waiting | It waits for my answer in its terminal. |
| `PermissionRequest` | blocked | It cannot go on until a permission is granted. |
| `Notification`, a permission prompt or a dialog | blocked | The same, for a prompt with no `PermissionRequest`. |
| `PostToolUse` | working | The tool ran: a permission was granted, or a question answered. |
| `Stop` | done | The turn ended. |
| `StopFailure`, `Interrupt` | done | The turn ended with an error, or I stopped it. The error is kept with the status. |
| `Notification`, idle | unchanged | It says nothing that `Stop` did not. |
| `SessionEnd` | none | The agent exited, and the session is at my shell prompt. |

Two changes come from komrade itself, not from a hook:

- **done becomes idle when I look.**
  Selecting the session's pane in HQ, or attaching to it, is looking.
  This is what lets the [roll-up of a workspace](../domains/sessions.md#status) say Done: a session is done, and I have not looked at it.
- **waiting by mail.**
  While a session waits in `komrade mail ask`, the [Walkie Talkie](../domains/walkie-talkie.md) says so, and its status is waiting until the answer arrives.

- **A status is live state, and is never kept.**
  The machine holds it in memory, and `sessions` states it in its live state, which the hub follows.
  After a restart of the daemon it is unknown until the next hook event, and an agent that is mid-turn sends one soon.
- **A session with no hooks has a status from its terminal.**
  The machine reads the title of its terminal and the process in front of its shell.
  A spinner in the title is working, a title that names a question or a permission is blocked, the agent CLI in front with a still title is idle, and my shell in front is none.
  It never says waiting or done, because a terminal does not tell a question from an answer.
- **Silence proves nothing.**
  An agent that sends no event for an hour is still what its last event said.
  A turn that ended with no report is for [supervision](../domains/orchestration.md#supervision), which hears that the session stopped, not that it went quiet.

## How mail reaches an agent

The [Walkie Talkie](../domains/walkie-talkie.md) keeps a message first, and then hands it to its recipient.
For a session, what the recipient is doing decides how and when.

| What the session is doing | How the mail is handed over |
|---|---|
| Its agent is mid-turn | At the next tool boundary: the `PostToolUse` hook answers with the mail as text for the model, which reads it on its next request. |
| Its agent's turn ends | The `Stop` hook holds the stop, with the mail as its reason, so the turn goes on and the agent reads it. |
| Its agent is idle | It is woken: the waiter, a hook that runs in the background from the end of every turn, exits with the mail, and the agent starts a turn with it. |
| Its agent is blocked on a permission, or waits for my answer in its terminal | The mail waits, and is handed over at the next tool boundary after I answered. |
| I am typing in it | The mail waits until I have submitted my prompt, and is then handed over with it, by the `UserPromptSubmit` hook. |
| It has no agent | The mail waits until an agent starts there, and the `SessionStart` hook hands it over. |
| Its agent CLI has no hooks | One line is typed into its terminal while it is idle and its prompt is empty: `You have 2 messages. Run komrade mail check.` The agent runs that command and reads them. |
| Its machine is off | The mail waits at the hub, which hands it over when the machine is back. |

- **Mail is handed over as facts, never pasted into a prompt.**
  The text the model reads says what arrived: from whom, of which type, in which safehouse, and its body.
  It gives no orders: how to act on mail is what [the skill](#the-skill) teaches.
  A message that is too long for one answer of a hook (10 000 characters for Claude Code) is handed over as its header and its start, with `komrade mail check <id>` to read the rest.
- **A held stop is held once in a row.**
  When the agent's turn already goes on because of a held stop, the next stop goes through, and the mail that is left waits for the waiter.
- **The waiter is answered only when it is safe to wake.**
  It waits on the daemon, and the daemon answers it when there is mail and no client of the session sent keys in the last few seconds.
  Its timeout is long; when it runs out with no mail, an idle agent gets its next mail as the typed line.
- **Nothing is ever typed into my own shell.**
  A line is typed only into an agent CLI with no hooks, only while it is idle, only on an empty prompt.
- **A message is handed over once.**
  The hook's answer says which messages it carried, and the Walkie Talkie marks them delivered when the daemon has answered the hook.
  A message that the agent was handed and did not act on is still in `komrade mail check`.

```mermaid
sequenceDiagram
  participant A as claude@komrade/fix-inbox
  participant H as komrade hook
  participant D as the machine's daemon
  participant W as Walkie Talkie
  Note over W: yuri's answer arrives, kept first
  A->>H: PreToolUse, Bash "cargo check"
  H->>D: event, with the session's token
  D-->>H: nothing to answer
  H-->>A: go on
  A->>A: runs cargo check
  A->>H: PostToolUse
  H->>D: event
  D->>W: mail for this session?
  W-->>D: message 813 from yuri, an answer
  D-->>H: the message, as text for the model
  H-->>A: additionalContext
  D->>W: 813 delivered
  A->>A: reads it on its next request
```

## How mail leaves an agent

- **`komrade mail send` from its shell.**
  The skill teaches it: `komrade mail send yuri --type question "Which Kafka version does gmq pin?"`.
  The CLI finds the address and the token in its environment, so the message is from the session.
  `komrade mail reply`, `komrade mail ask` and `komrade mail check` work the same way.
- **Proposed: the agent's own send-message tool, caught by a hook.**
  Claude Code has its own messaging between sessions on one machine, the tool `SendMessage`.
  To reach another machine it needs its Remote Control, which komrade makes unnecessary: see [what the Walkie Talkie is for](../domains/walkie-talkie.md#what-it-is-for).
  A `PreToolUse` hook matches it by name: when its `to` is an address of komrade, the hook hands the message to the Walkie Talkie and refuses the call, with a reason that says the message was sent and under which id.
  A hook can refuse a call with a reason, and cannot answer it, so the agent reads a refusal that says its message went out.
  A `to` that is no address of komrade is let through.
  See [the open question](../open-questions.md#the-agents-own-send-message-tool).

## The skill

komrade ships one skill, in the plugin that every agent it starts is handed.
It teaches any agent komrade's CLI, in the agent's own terms:

- **Who am I**: `komrade whoami` prints the address, the workspace, and the task and dispatch when there is one.
- **Check my mail**: `komrade mail check`, and what each type of message asks of me.
- **Send, reply, ask and wait**: `komrade mail send`, `reply` and `ask`, which waits for the answer.
- **Add a repository**: `komrade workspace add-repo . <repo>`, when the work turns out to touch another repository of the project.
- **Report done**: `komrade done` with an outcome and a short report, once, for a dispatched worker.
- **For a coordinator**: missions, tasks and their dependencies, dispatching a worker, gates, and ending the turn to be woken by mail.

The rules it gives a worker and a coordinator are in [orchestration](../domains/orchestration.md).
What the skill says of mail is in [the Walkie Talkie](../domains/walkie-talkie.md): answer what is asked, and send no acknowledgements.

## Who asks

Every operation of the [control plane](control-plane.md) says who asks, and a feature receives it with the operation.

| Actor | How it proves itself |
|---|---|
| Me | A request on the Unix socket with no session token: the socket's owner is me. HQ, the picker, the CLI in my own shell. |
| A session, by its address | A request on the Unix socket with the token it was started with. `komrade hook`, and the CLI run by its agent. |
| A free session, by its machine and its name | The same, with a token that names it on its machine. It only reports what its agent does. |
| A Komrade | The token of its home session, which names the Komrade. |
| A machine | Its key on the mesh. |

- **The token is the session's address, signed by its machine's daemon.**
  A free session has no address, and its token is its name on its machine, signed the same way.
  The daemon keeps no list of tokens, and still knows one after a restart.
  The signature also covers when the session started, so the token of a session that ended is refused, even when a later session has the same name.
- **A session acts as itself, and as nothing else.**
  It may send mail from its address, reply, check its own mailbox, ask and wait, report on its own dispatch, and, as a coordinator, start missions, tasks and dispatches in its factory.
  It may [add a repository](../domains/workspaces.md#adding-a-repository) of the project to its own workspace, and to no other.
  It may not act as another address, read another mailbox, resolve a gate, give a verdict in review, or change the fleet.
  A gate and a verdict wait for a human: for me.
- **The token is no sandbox.**
  An agent runs as my user, so it can reach the socket without its token, and is then me.
  The actor says who asks, for the rules of mail and orchestration and for the journal; keeping an agent from what my user may do is not komrade's job.

## Other agent CLIs

What komrade does with Claude Code needs these of an agent CLI, and each has a fallback.

| What komrade needs | Used for | With none |
|---|---|---|
| A way to start it with a model and a brief | Starting an agent | It cannot be an agent of komrade. |
| Hooks installed for one session, apart from my settings | Everything below | Its status comes from the terminal, and mail from the typed line. |
| Events at the start of a turn, a tool, a permission, the end of a turn | Status | The title of its terminal, the process in front. |
| Text for the model at a tool boundary | Mail mid-turn | Mail waits until the agent is idle. |
| Holding the end of a turn with a reason | Mail at the end of a turn | Mail waits until the agent is idle. |
| Waking an idle agent from a hook | Mail to an idle agent | One line typed into its terminal, while it is idle and its prompt is empty. |
| Refusing a tool call with a reason | Catching its own send-message tool | It sends mail with `komrade mail send` alone. |
| A way to resume a conversation by its id | Resuming | A new agent in the same session, with a brief that says where the last one was. |

Codex has hooks too.
Which of its events may answer, and how, is checked against the agent CLI when `komrade_agents` gains its entry, and written there.

## What is left out

- **Reading an agent's transcript.**
  Every hook event carries the path of the transcript, and komrade does not read it.
  The status, the mail and the journal come from events and operations.
- **Usage and cost.**
  What an agent spends in tokens or money is not counted.
- **Structured chat sessions.**
  An agent always runs in its terminal.
  komrade does not drive an agent CLI through a programmatic interface or draw its conversation in HQ.
