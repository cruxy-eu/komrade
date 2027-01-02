# The CLI

The `komrade` binary is one of four clients of the [control plane](architecture/control-plane.md), next to HQ, the picker and the menu bar item.
Every command below is one operation of a feature, or a few, sent to the daemon of the machine it runs on.
Nothing here reads a file of komrade, runs git or speaks to tmux itself, except the commands that open a terminal, and to ask which tmux session and which client I am in.
Without a daemon a command stops, and says how to start one.

These commands are a proposal: the names are suggestions, and the [plan](plan.md) builds them with the feature each belongs to.
Three kinds of user type them: me, a script, and an agent in a session.

## What a command names

| It names | As | Examples |
|---|---|---|
| A factory | Its name or an alias. No address names one. | `acme` |
| A project | Its name or an alias. | `komrade`, `platform` |
| A workspace | Its project, its folders and its name. Inside a workspace: `.`. Loosely: words of its address, its title, its branch or its prompt, and a branch with a slash where [no project is called so](architecture/addresses.md#the-four-forms). | `komrade/fix-inbox`, `platform/0.19/main`, `.`, `inbox selection`, `fix/offset` |
| A session | Its name in its workspace. The project may be left out when it is the one I am in, or when one project alone has that workspace. A free session: its name on this machine. Any: its ID, or the 8 characters of it that komrade prints. Inside a session: nothing, it is this one. | `claude@komrade/fix-inbox`, `claude@fix-inbox`, `terminal@.`, `notes` |
| A Komrade | Its name. | `yuri` |
| Me | My name. | `tom` |
| A machine | Its name. Only where a machine is the subject. | `minipc` |

An [address](domains/workspaces.md#address) is a workspace, a session, a Komrade or me, but a [free session](domains/sessions.md#the-free-session), which has none.
No command needs a machine to find a workspace, a session or a Komrade.

Every command takes `-o json`, which prints what the operation answered.
*Built* for `komrade whoami`, `komrade session list`, `komrade radio`, `komrade questions` and `komrade journal`.
A command that changes something takes `--request <id>`: sent twice with the same id, it happens once.
*Built* for `komrade radio` alone.
A command whose lines nobody reads any more, as in `komrade workspace list | head -1`, leaves them out and does the rest of its work.

## Inside a session

`komrade agent` starts the agent of a session with two variables, and that of a free session with the second alone:

| Variable | Holds |
|---|---|
| `KOMRADE_ADDRESS` | The address of the session as the agent started: `claude@komrade/fix-inbox`. It is for reading. |
| `KOMRADE_TOKEN` | What proves that a request comes from this session. |

An agent never passes its own address: the token says [who asks](architecture/agents.md#who-asks).
In my own shell neither is set, also in a session, and a command there is mine.
komrade never hands them on to a [tmux server that it starts](architecture/fleet.md#the-seam).
The one exception is a server that an agent started itself, by typing `tmux`: its shells have the variables of that agent, and ask as it.

Every command looks at them, and asks as the session that it runs in.
One that speaks for whoever runs it, such as `komrade radio`, is refused where no session is proven, and every other one [asks as me](architecture/agents.md#who-asks) there.

| Command | Does |
|---|---|
| `komrade stop [-f]` | Removes the workspace of this session, with every other session of komrade's in it, as `komrade workspace rm .` does, but for the agent of this session: whether that works is no question. In an adopted clone it ends only this session. A free session goes with the worktree that was made for it, when there is one. It switches my terminal to the [lobby](architecture/fleet.md#removing-a-session-and-the-lobby), which runs the picker. When work would be lost, or an agent works in another session there, it asks in a tmux popup over my client, so an agent can run it too. `-f` asks nothing. |
| `komrade whoami` | Prints the address of this session, its workspace, its project with its factory, what I am called, and the dispatch it works on when it has one. In my shell it prints my name. `-o json` prints it as JSON, and `-o name` the address alone, which fails in a free session. |
| `komrade agent <cli> [<brief>] [--model <m>] [--brief-file <f>] [--resume] [-- <arguments>...]` | Starts an agent in this session, with komrade's hooks and its skills, so that it has a status and gets its mail. What follows `--` goes to the agent CLI as it is. The command becomes the agent, so keys, signals and the exit code are the agent's own. `--resume` continues [the last conversation](architecture/agents.md#resuming) of this session. |
| `komrade agent list` | Lists the agent CLIs komrade knows, and which are installed here. |
| `komrade hook <cli> [--waits \| --wakes]` | What a hook of an agent CLI runs. It reads the event of that CLI from its input, tells the daemon, and prints what the daemon answers for the hook. With `--waits` it waits for my answer to [the question](domains/questions.md) that a dialog asks, and prints that. With `--wakes` it waits from the end of a turn until its agent [has mail that is worth another one](architecture/agents.md#how-mail-reaches-an-agent), and prints the line that wakes it. Nobody types it. |

- **`komrade agent` runs in a session of komrade's alone**, needs a daemon, and refuses while an agent that it started runs in that session.
- **`komrade whoami` asks the daemon**, so it says what the daemon takes the caller for, and needs one that runs:

  ```
  claude@kp/0.19/main
    workspace  kp/0.19/main
    project    kp, of the factory acme
    the user   tom
  ```

  With `-o json` the same is `{ "address": "claude@kp/0.19/main", "workspace": "kp/0.19/main", "project": "kp", "factory": "acme", "me": "tom" }`.
  In my shell the `address` is `tom`, and in a free session it is `null`; both leave the workspace, the project and the factory out.
  It fails when the token does not hold, and in an agent that komrade did not start.
- **The one agent CLI is `claude`.**
- *Not built yet*: `--brief-file`, `komrade agent list`, and the dispatch in `komrade whoami`.
  Next to the two variables above, an agent has `KOMRADE_SESSION`, the ID of its session, `KOMRADE_AGENT_RUN`, that of its start, `KOMRADE_BIN`, the komrade that its hooks run, and `KOMRADE_SOCKET`, the socket of the daemon.

## Factories

| Command | Does |
|---|---|
| `komrade factory list` | Lists the factories of the fleet, each with its projects, its Komrades, its hub, and who works its board. |
| `komrade factory show <factory>` | One factory: its aliases, its hub, its projects with their repositories, its Komrades. |
| `komrade factory add <name> [--alias <a>]... [--hub <machine>]` | Declares a factory. It has no directory: its projects have. Its hub is this machine unless one is named. |
| `komrade factory set <factory> [--alias <a>]... [--no-aliases] [--board nobody\|<komrade>]` | Changes its aliases, or which of its Komrades works its board. |
| `komrade factory move <factory> --hub <machine>` | Moves its state to another machine, with that of all its projects. |
| `komrade factory rm <factory>` | Removes a factory with no project and no Komrade left. It names those that are left. |

*Not built yet*: `komrade factory move`, and `--board` of `komrade factory set`.

## Projects

| Command | Does |
|---|---|
| `komrade project list [--factory <f>]` | Lists the projects of the fleet under their factories, each with its repositories, its default set and its codes when it has any. |
| `komrade project show <project>` | One project: its factory, its repositories, its aliases, its directory, its workspaces. |
| `komrade project add <name> --factory <factory> [--dir <path>] [--repo <url>]... [--default <repo>]... [--code <code>=<repo>]... [--alias <a>]...` | Declares a project of a factory, with its directory on this machine, which is made when it is not there. With no `--dir` it is below `[daemon] workspaces_root`. Its repositories are those of the clones in its directory, and those that `--repo` names, by the URL of a remote, which a machine with no clone [clones from](domains/workspaces.md#cloning-one), or as `github.com/owner/name`. `--default` names, in the same way, those that a new workspace takes when I name none, and each of them is the project's too. `--code w=github.com/owner/name` gives a repository its [code](domains/workspaces.md#a-code-for-a-repository). *Assumed*: `--factory` may be left out when there is one factory; with several the refusal names them. |
| `komrade project set <project> [--factory <factory>] [--dir <path>] [--repo <url>]... [--default <repo>]... [--no-default] [--code <code>=<repo>]... [--no-code <repo>]... [--alias <a>]... [--no-aliases]` | Changes its factory, its directory on this machine, its repositories, its [default set](domains/workspaces.md#the-default-set), the codes of its repositories, or its aliases. *Assumed*: it goes to another factory only when both have the same hub. What it names replaces what the project had; `--no-aliases` takes every alias away, and with `--no-default` a new workspace takes every repository again. `--repo` leaves the default set alone. `--code` changes the [code](domains/workspaces.md#a-code-for-a-repository) of the repository it names and `--no-code` takes it away, and every other repository keeps its own. |
| `komrade project rm <project>` | Removes a project that has [no workspace left](domains/workspaces.md#removing-a-project) but clones, which stay on their disk. It names those that are left. |

*Not built yet*: `komrade project show`.

## Workspaces

| Command | Does |
|---|---|
| `komrade workspace list [--factory <f>] [--project <p>] [--archived] [--needs-me]` | Lists workspaces as a tree: project, workspace, sessions with their status. The discovered worktrees of each project follow its workspaces. `--archived` lists the archived ones too. The title of a workspace follows it, in quotes, when it is not its name. |
| `komrade workspace show <workspace>` | One workspace: its worktrees, its stack, its pull requests, its sessions, its parent. |
| `komrade workspace start [<project>[/<folder>]] <prompt>... [--name <n>] [--repo <r>]... [--base <branch>] [--parent <workspace>] [--on <machine> \| --label <l>] [--agent <cli> \| --terminal] [--model <m>]` | Makes a workspace from a prompt: a name, a branch, a worktree for each repository, and a first session. The repositories are the [default set](domains/workspaces.md#the-default-set) of the project unless `--repo` names others. The project and the folder are those of the directory I am in when none is named. It is placed anywhere unless `--on` or `--label` says otherwise. `--parent` stacks it on another workspace. |
| `komrade workspace adopt [<path>] [--name <n>]` | Takes a worktree I made by hand, the one around the path, or around the directory I am in, as a workspace of the project whose directory it is below. It prints the address, the directory and the branch of the workspace. Its name is made from its directory unless `--name` says one; a name that is taken is refused. |
| `komrade workspace add-repo <workspace> <repo>` | Adds [another repository](domains/workspaces.md#adding-a-repository) of its project to a workspace, on the branch of the workspace: `komrade workspace add-repo . widgets`. The repository is named by its name, with its owner, by its [code](domains/workspaces.md#a-code-for-a-repository), or in full. A word that is the code of one and the name of another is refused, with both. An agent uses it for its own workspace. It is refused when the directory of the workspace is a worktree itself. |
| `komrade workspace open <workspace>` | Switches my terminal to its last session, and starts a terminal session when it has none. Outside tmux it attaches. The last is the one that was started last, one that runs before one that does not: komrade does not know which one I used last. |
| `komrade workspace rename <workspace> --title <t>` | Changes its title, of 60 characters at most and with no control character, and says the one it had. Its name, its address and its directory stay. |
| `komrade workspace archive <workspace>` | Removes its directory and keeps its branches, so it can be restored. It ends all its sessions, and asks first while an agent works in one. |
| `komrade workspace rm <workspace> [--force]` | Removes it, and ends all its sessions. It asks while an agent works in one, and before work is lost or a worktree is forgotten; `--force` does not ask. |
| `komrade workspace forget <workspace>` | Drops the record of a workspace that [cannot be read](domains/workspaces.md#a-record-that-cannot-be-read), by its address. Nothing on a disk changes. |
| `komrade pick [--new]` | Opens the picker. `--new` opens it on the dialog that starts a workspace. |

`komrade start <prompt>...` is short for `komrade workspace start`.

- **The daemon reads the prompt**, as it does for [the smart input](domains/hq.md#the-smart-input) of HQ: it may be words, a branch, `#88`, `widgets#88` or a link.
  Words are a name here: no forge is asked which titles have them.
  `workspace start` starts the best of what `propose-workspace` answers, and asks nothing.
  Before it does, it says the name, the branch, and what that starts from in each repository.
  While the daemon still reads the workspaces of the project, as it does when it starts, the command says so and waits, for some twenty seconds at most.
- **It starts nothing that is only like my words.**
  When `fix/offset` cannot be made, because there is a branch `fix`, it says so, also when there is a `hotfix/offset`.
- **It starts nothing, and says why, when that is no new workspace**: one that is there already, a branch that a worktree has checked out, a number that several repositories have, or one that no pull request and no issue has.
- **The first word is the project, or a folder of it, when it names a project**: `komrade start platform/0.19 fix the inbox`.
  A prompt in quotes is a prompt as a whole: `komrade start "platform is slow"`.
  A path before other words that names no project is refused, because it is most likely mistyped.
- **Without one, the workspace goes next to the workspace or the worktree I am in**, in the same folder.
- **`list --factory` takes its name or an alias**.
- **`list --needs-me` keeps the workspaces with a session whose agent waits for me, is blocked, or failed and I did not look since**, each with all its sessions.
  It goes by the rule by which a session puts its workspace in [`Inbox`](domains/hq.md#the-inbox-is-a-filter), so one that is done does not count.
  What else `Inbox` keeps, such as an unread change or a failed check, is not in it, and neither is a worktree that nobody adopted.
  An archived workspace is in it only while its archive is unfinished, or with `--archived`.
  A project of which not everything is known keeps its heading, which says so, and a record that cannot be read keeps its line, because a workspace that needs me may be behind either.
- **`--agent claude` starts the first session with Claude Code**, and `--model` says with which model.
  Without it the first session is a terminal.
  The agent is told my prompt first, as I wrote it, or which pull request or issue the workspace is for, `github.com/acme/widgets#88: retry failed uploads`, with [its text](architecture/agents.md#starting-an-agent).
  When that text cannot be read, or not all of it is told, the command says so on its error output and goes on.
  *Assumed*: a prompt of one word is a name or a branch and says nothing to do, so the agent is told nothing, and waits for me.
- **When the agent does not start, the workspace stays, with a terminal**, and the command says why and fails.
- **When the daemon does not say how it went, the workspace may be there**, and the command says that it does not know.
- *Not built yet*: `--terminal`, which says what is the case without `--agent`, and `--label`.

- **`show` reads the pull requests from the inbox**, and says so when a forge has said nothing yet, or cannot be asked.
  Review asks the forges when somebody begins to look, so a second try a moment later may say more.
- **`archive` and `rm` first ask komrade to end the workspace with no consent.**
  When work would be lost, a worktree was not found or lost its `.git`, or an agent works in a session, komrade answers with each of them, and nothing ends.
- **Then they show all of that, and ask me once.**
  Of a session with an agent of which nothing is known they say that it may be working, and that alone is never asked about.
  Enter alone is no.
  When I agree, they ask again with a [consent](architecture/control-plane.md#the-operations-of-workspaces) that names exactly those paths and those sessions.
- **`rm --force` skips the question, and nothing else.**
  It too names only the paths and the sessions that komrade just reported.
  When something else turned up meanwhile, it is refused, says what, and does not try again by itself.
- **They ask in my terminal, or in a tmux popup when they run in a tmux session without one**, as an agent runs them.
  When nobody can be asked, or the popup gives no answer because another one is open, nothing goes.
  They say what I run in a terminal to be asked, and `rm` says too that `--force` asks nothing and loses all of it.
- **A workspace that I name by words of it is asked about first**, unless I force it.
  Words with a slash are refused with `--force`, because they may be an address that I mistyped, and the refusal names the address to use.
  `rename` asks too, and in no terminal it is refused.
- **No consent ends a workspace while the directory of its project is missing or cannot be read**, and `--force` does not either.

## Sessions

| Command | Does |
|---|---|
| `komrade session list [<workspace>]` | Lists the sessions of a workspace, or of all, the free sessions of this machine among them, each with what its agent does, and which one is the main one of its workspace. `-o json` says nothing of the agent. |
| `komrade session start [<workspace>] [--name <n>] [--agent <cli> [--model <m>] [--brief <text>]]` | Starts a session: a terminal, or a terminal with an agent in it. With no workspace named, it starts in the workspace of the directory I am in, and in a plain directory it starts a [free session](domains/sessions.md#the-free-session) there. |
| `komrade session open <session>` | Switches my terminal to it, on this machine. |
| `komrade attach <session>` | Opens it wherever it runs: on another machine, its terminal comes over the mesh. |
| `komrade session rename <session> <name>` | Renames it, and says the name it had. |
| `komrade session main <session>` | Names it the main session of its workspace, which gets the mail to that. An agent cannot. |
| `komrade session end <session>` | Ends it. Its workspace, or its directory, stays. |
| `komrade session read <session> [--lines <n>]` | Prints what is on its screen, or the last lines of that. |

- **`session end`, `session rename` and `session main` ask first when I name the session by its directory, its branch, its prompt or fewer than 8 characters of its ID**, and in no terminal they refuse.
  By its address, its ID or the name of a free one, they ask nothing.
- **`claude@main` is the one in the project I am in when several workspaces are called `main`**, and all three ask first then too.
  `session rm` does not look where I am, and refuses.
- **`attach` does what `session open` does**, until the sessions of other machines can be reached, in [step F6](plan.md#f6-attach-from-anywhere).
- **`pick` and `session pick` are one command**, and `--new` opens it on the dialog that starts a session for now.
- **`session list <workspace>` takes a workspace as `workspace show` does**: its address, `.`, or words that only it has.
  For words it says on stderr which workspace they mean, and its table has the name of each session.
- **`session start` takes a workspace only with `--name`, for now**: `komrade session start fix-inbox --name claude`.
  Then it makes no worktree, and a name that is taken in the workspace gets a number, `claude-2`.
  With no workspace named, it starts in the directory I am in.
  Without `--name` its words are a description, and in a repository it makes a worktree for them, until [step D6](plan.md#d6-the-old-factory-leaves).
  It says on stderr that it made one, and on which branch.
  `.` and the address of a workspace that exists are no description: without `--name` they are refused.
  With `--switch` nothing is refused, because a script passes on what I typed.
- **`session start --agent claude` makes no worktree, also without `--name`**: its words name a workspace, and its session is called `claude`.
  `--brief` is what the agent is told first.
- *Not built yet*: leaving the session out inside a session.

## The Walkie Talkie

For me and for agents.
The [skills](architecture/agents.md#the-skills) teach an agent these.

| Command | Does |
|---|---|
| `komrade radio send --to <address> --subject <s> [--body <text> \| --body-file <f>] [--type note\|escalation] [--in <safehouse>] [--wait [--timeout <t>]]` | Sends a message. With `--wait` it blocks until a message replies to this one, prints that and marks it read. `--body-file -` reads the standard input. |
| `komrade radio reply <message> [--body <text> \| --body-file <f>]` | Replies to a message, in its safehouse. `--body-file -` reads the standard input. |
| `komrade radio check [--wait [--timeout <t>]] [--peek]` | Prints the unread mail of this address and marks it read. `--peek` leaves it unread. `--wait` blocks until there is some. |
| `komrade radio list [--address <a>] [--unread]` | Lists safehouses, and marks nothing. `--address` is for me alone. |
| `komrade radio show <safehouse>` | One safehouse, whole, also by a message in it. It marks nothing. |
| `komrade radio listen [<address>\|<safehouse>] [--last <n>]` | Prints each message as it is sent, until Ctrl-C: of everybody on this daemon, or of one session, one workspace or one safehouse. `--last` prints that many of the last ones first, 1,000 at most. It marks nothing, and is for me alone. |

*Built*.

- **`--type escalation` is refused when it is to me**, and the text names `komrade ask`.
- **`--wait` waits as long as it takes, or as long as `--timeout` says**, such as `90s` or `5m`.
  It goes on while the daemon starts again, and says once that it gives no answer.
  So it does while the mail cannot be read now, and it says once on standard error what is not known.
- **A command that is stopped while it waits took no mail.**
- **The exit code is 3 when the time was over first**, 1 when something failed, and 0 when the mail is there.
  A reply that comes later is there with the next `check`.
- **`send --wait -o json` prints one document**: `sent`, as `send` answers it, and `checked`, as `check` does, with no message when the time was over.
  What was sent is on standard error before the wait.

- **A command asks as whoever runs it.**
  In a session it shows the token of that session, and in my shell it is me.
  A command of an agent that komrade does not know is refused, because it would speak in my name.
- **What I read is in the theme, and what an agent reads is plain.**
  I read "Radio silence. No unread mail for tom.", and an agent "No unread mail for claude@kp/0.19/main."
  Of a line that both read, the facts come first and the theme only closes it: "Sent to tom: msg-7f3a9c-820. Over."
  When no agent of komrade runs in the session that it is for, the line says so, and that the message waits for one.
- **A message is sent once.**
  When the daemon gives no answer, the command asks it three times under one ID, and then prints that ID for `--request`.
  When no daemon runs, it says that nothing was sent, and keeps nothing to send later.
  With `--request` it never says so, because an earlier try may have sent it.
- `check` says how many messages are left, and which ones the daemon cannot read.
  It is never silent about mail that it could not hand over.
- `-o json` prints the answer of the daemon as one document.
- **`listen` never leaves a gap without saying so.**
  When the daemon stops, it says "Lost contact", and tries again ever later, every five seconds in the end.
  Once the daemon is back, it says how many messages came meanwhile, and prints them all.
  When the archive of that daemon is older than what was printed, it says that too, and goes on from there.
- **A message that cannot be read is named in its place.**
- **A line of komrade starts with `-- ` in `listen`, and a line of a sender with `> `.**
  A message has the form that it has in `show`.
- **`listen -o json` prints one document on each line**: a message with its `position`, or a `notice`, which is `listening`, `lost`, `back`, `older` or `renamed`.
- Ctrl-C ends `listen` as it ends any command. It ends with 0 as soon as whatever reads its lines is gone, also when no message comes, and with 1 when no daemon runs as it starts.

## What agents ask me

| Command | Does |
|---|---|
| `komrade ask '<question>' [--body <text> \| --body-file <f>] [--option '<answer>: <what it leads to>']... [--recommend '<answer>: <why>' \| --no-recommendation '<why>'] [--holds-up '<what>'] [--without-an-answer '<what happens then>'] [--can-undo \| --final] [--ticket <key>] [--code <path>:<from>-<to>]... [--at <commit>]` | Asks me something, prints the ID of the question, waits, and prints my answer. |
| `komrade ask --wait-for <question>` | Waits again for the answer to a question that the session asked, by its ID or the beginning of it. It asks nothing. |
| `komrade questions [-o text\|json]` | Prints [the list](domains/questions.md): what agents ask me, who stands still in a terminal, and what ended in the last ten minutes. When it is not known of every agent, it says so, and never that nobody waits. |
| `komrade questions <question> [-o text\|json]` | Prints one question alone, open or over, by its whole ID. |
| `komrade questions --over [--before <question>] [-o text\|json]` | Prints [the decision log](domains/questions.md#the-decision-log) by day: the last 50 questions that are over, each with what was answered or that nothing was, or the 50 that ended before one of them, by its whole ID as the command prints it. |
| `komrade delete-question <question> [-y]` | [Deletes a question](domains/questions.md#i-delete-a-question) that is over, or that cannot be read, by its whole ID. It prints the question and asks first, and not with `-y`. |
| `komrade answer <question> <answer>...` | Answers a question, with one answer for each part of it. |

`komrade ask` is for an agent alone, and the others are for me alone: they ask as the session they run in, so an agent that runs one is refused and told why.
All are built.

- **`komrade ask` runs in the background of an agent**, which [works on](domains/questions.md#who-works-on-while-it-asks) meanwhile.
  It has no time limit.
- **It says what is missing**, and asks nothing, when a question has answers to choose from and does not say what they lead to, or what its agent would do.
  An answer whose end nobody knows says so in its place, as `drop it: nobody here knows who uses it`.
- **`--code` names [the code that the question is about](domains/questions.md#the-code-it-is-about)**, up to four times: `src/sync.rs:88-120`, or `src/sync.rs:88` for one line.
  The path is from where the command runs, and the command reads the lines itself.
  With `--at` they are those of that commit, by any name that git knows for it.
  Without it they are those of now: of the last commit when the file is as in it, and from the disk when not, which the question says.
- **Nothing is asked when the code cannot be read**, and the text says why: no such file or commit, a line past the end, no text, or more than a question takes.
  Refused too are a file that git ignores, because it may hold a secret and the question is kept for good, and one outside the repository that it was typed in, also through a link.
  A file that git ignores now is refused with `--at` as well, when an older commit has it.
  One that was added with `git add -f` counts as not ignored, as for git itself.
- **A question with more than 1 MiB in it is refused before it is sent**, such as one with a large `--body-file`.
- **Without a daemon nothing is asked**: it says so, and its exit code is 1.
  A daemon that goes away later is waited for, and is asked again, under the same ID, when it does not know the question.
- **When it is stopped, the answer comes as mail.**

- **An answer is a number, `1,3` for several, own words, or both, as `2: but not today`.**
  For a part with nothing to choose from, all of it is own words.
  The colon needs a space after it, so `2:30` is words, and never the answer 2.
  The command prints what it sent with the text of the answers.
- **An answer can be corrected** by answering again, until its agent was told the one before.
  To [change it after that](domains/questions.md#another-answer) is for HQ alone, and `komrade questions --over` has every answer, with the one that counts.
- **`komrade answer` waits five seconds for the agent to take it.**
  When it does not, the answer is there all the same, the command says that it was not taken yet, and its exit code is 3.
  One that came too late, because the question ended with something else, is a failure, and says how it ended.
- **While what is decided is not [kept](domains/questions.md#what-is-kept), `komrade answer` and the list of `komrade questions` say so**, with why.
- **What an agent wrote stands behind `>`**, so none of it looks like a line of komrade.
- **`komrade questions` names the file, the lines and the commit** of the code of a question, and `-o json` has its lines, which of a question that is over come only with that question alone.
- **A permission stands with what it is for** below it, on one line that ends where the terminal does.
  `-o json` has all of it.

## Stamps

| Command | Does |
|---|---|
| `komrade stamp resolve --change <repository>:<branch> <number>` | Marks a [stamp](domains/reviewing.md#what-an-agent-does-with-stamps) as resolved, by its number in the message, as `komrade stamp resolve --change github.com/acme/gadgets:fix-inbox 14`. |
| `komrade stamp answer --change <repository>:<branch> <number> (--body <text> \| --body-file <file>)` | Says something to a stamp [in its thread](domains/reviewing.md#threads), where I see it at the code. The stamp stays open. |

They are for the agent that the stamp was sent to, and the message with the stamp has the first one whole.
Both are built, and no message or skill names `stamp answer` before HQ shows threads: until then an agent answers in the mail.
Asked twice, each says the same.
A stamp that was sent to another workspace is refused, and so is one that was not sent.

## Orchestration

| Command | Does |
|---|---|
| `komrade mission create <factory> <objective>...` | Opens a mission, with whoever asks as its coordinator. |
| `komrade mission list [<factory>]`, `komrade mission show <mission>` | Lists missions, or one with its tasks. |
| `komrade mission hand-over <mission> <address>` | Another session coordinates a mission from now on, or I do. |
| `komrade mission close <mission>` | Closes a mission whose tasks are settled. |
| `komrade task create [--mission <m>] [--project <p>] [--title <t>] (--brief <text> \| --brief-file <f>) [--after <task>]...` | Adds a task. `--after` names the tasks it depends on, and `--project` the project its work is in: without it, the one I am in. |
| `komrade task list [<factory>] [--mission <m>] [--ready] [--status <s>]` | Lists tasks. `--ready` lists what can be dispatched now. |
| `komrade task show <task>` | One task: its brief, its dependencies, its dispatches, its changes. |
| `komrade task note <task> <text>...` | Adds a note of progress. It wakes nobody. |
| `komrade dispatch start <task> [--agent <cli>] [--model <m>] [--on <machine> \| --label <l>] [--in <workspace>]` | Starts a worker for a task: a child workspace, a session, an agent, and the brief. `--in` uses a workspace that exists. |
| `komrade dispatch list [--mission <m>] [--open]`, `komrade dispatch show <dispatch>` | Lists dispatches, or one with how it stands. |
| `komrade dispatch read <dispatch> [--lines <n>]` | Prints what its worker's terminal shows. |
| `komrade dispatch stop <dispatch>` | Stops its worker. The task goes back to ready. |
| `komrade done [--failed] <summary>...` | A worker's one report on its dispatch: done, or that it could not finish. |
| `komrade gate open <task> '<question>' [--option '<answer>: <what it leads to>']...` | Asks a human to decide. |
| `komrade gate list [<factory>]`, `komrade gate resolve <gate> <resolution>...` | Lists the gates that wait, and settles one. |
| `komrade board <factory> [--mission <m>]` | Prints the board: the tasks in their columns. |

*Not built yet*: none of these commands.

## Komrades

| Command | Does |
|---|---|
| `komrade roster` | Lists the Komrades of the fleet, under their factories: where each lives, what it is doing, what wakes it. |
| `komrade roster show <komrade>` | One Komrade: its factory, its home, its triggers, its missions, when and why it last woke. |
| `komrade roster add <name> --factory <factory> --agent <cli> [--model <m>] [--home <machine>]` | Declares a Komrade of a factory. Its home is this machine unless one is named. |
| `komrade roster trigger <komrade> --on mail \| --every <schedule> \| --when <kind> [--project <p>]` | Adds a trigger. `--when` is a kind of journal entry, such as `task-ready` or `pull-request-opened`. |
| `komrade roster untrigger <komrade> <trigger>` | Removes one. |
| `komrade roster wake <komrade> [<brief>...]` | Wakes it now. |
| `komrade roster pause <komrade>`, `komrade roster resume <komrade>` | Stops and restarts its triggers. Its mail is kept. |
| `komrade roster rm <komrade> [--keep-home]` | Removes it. Its home directory is kept when asked. |

`roster` is used because `komrade komrade` reads badly.

*Not built yet*: none of these commands.

## The journal

| Command | Does |
|---|---|
| `komrade journal [--follow] [--since <entry>] [--kind <k>] [--actor <address>] [--factory <f>] [--project <p>] [--machine <m>] [<words>...]` | Prints the journal, newest last. `--follow` keeps printing. `--since` prints what comes after an entry, `entry-7f3a9c-816`. |
| `komrade journal budget` | What each forge was asked this hour, what it cost, and what is left. |

The journal is [for me alone](domains/journal.md#who-reads-it): the command asks as the session it runs in, so an agent that runs it is refused and told why.

*Built today*: `komrade journal [--follow] [--since <entry>] [-o text|json]`.
The rest of the table comes later.

- **It prints everything that the daemon holds**, the last [`journal.tail`](domains/journal.md#retention) entries, one line for each entry: `komrade journal | tail -50` has the last fifty.
- **`-o json` prints one entry on each line**, the same with `--follow` and without, for `jq`.
  A character of a name that no reader sees is written as its escape there, as it is in text.
- **`--since` prints everything after an entry**, as far back as the journal is kept, and with `--follow` goes on from there.
  The command says at its end which entry was its last, and each entry has its `id` in the JSON, so a script keeps the last one and passes it again.
  While nothing is kept neither is there, because such an entry [is none to go on from](domains/journal.md#reading).
  When the daemon does not bring all of it, the command fails, and names the last entry before what is not printed.
  A number alone is refused, with the form that it takes.
- **With `--follow` it goes on when the daemon starts again**: the numbers go on, and the first new entry says that the daemon started.
  What happened meanwhile is read, and when some of it is not there any more, it says how many entries are missing.
  What the daemon has and does not bring is passed over, and the command says how many entries that are and after which one.
- **It says when what happens is not kept**, and why, and when it is again; and when the daemon gives a number once more that was printed before, because that entry [was not kept](domains/journal.md#how-an-entry-is-kept).
- **What komrade says of itself is on standard error**, with `-- ` in front, so a pipe has the entries alone.

## The fleet

| Command | Does |
|---|---|
| `komrade machine pair` | Prints a ticket on a machine that is to join. |
| `komrade machine add <name> <ticket>` | Brings that machine into the fleet. |
| `komrade machine list` | Lists the machines: which answer, what each is the hub of, how much runs on each. |
| `komrade machine show <machine>` | One machine, with what is placed on it. |
| `komrade machine label <machine> <label>... [--capacity <sessions>]` | Sets its labels and how many sessions it takes. |
| `komrade machine rm <machine>` | Takes it out of the fleet. It refuses while it is the hub of a factory or the home of a Komrade. |

*Not built yet*: `komrade machine show` and `komrade machine label`.

## The daemon and its clients

| Command | Does |
|---|---|
| `komrade daemon` | Runs the daemon. |
| `komrade daemon install`, `komrade daemon uninstall` | Runs it as a service of my user, or stops doing so. `install` waits some seconds until the daemon of the service answers. When that one has its socket by then and gives no answer yet, as while it brings a large archive to its version, `install` says so and where to look, and does not fail. Otherwise it fails and says where to look. On Linux, `install` says when [lingering](architecture/fleet.md#the-daemon) is off, with which the daemon ends after my last logout, and how to switch it on. |
| `komrade daemon status` | Whether it runs, which roles it has, and what it listens on. |
| `komrade hq` | Opens komrade HQ, the `komrade_hq` next to `komrade`, on macOS, and leaves it running. When it is open for the same daemon already, [its window comes to the front](domains/hq.md#one-window) instead, a line says so, and nothing is started. Closing the terminal does not close it, and what it logs goes to `hq.log` in the data directory, which starts anew above 5 MiB, with the one before kept as `hq.log.old`. It says so when the app is not installed, and how to get it. |
| `komrade menubar install`, `komrade menubar uninstall` | The menu bar item, on macOS. |
| `komrade skill install [<agent-cli>]` | Puts komrade's skills where an agent CLI finds them, for agents I start by hand. |

*Not built yet*: `komrade daemon status` and `komrade skill install`.

## What becomes of today's commands

| Today | In the target |
|---|---|
| `komrade session start <prompt>` | `komrade workspace start <prompt>`, or `komrade start <prompt>`. |
| `komrade session pick` | `komrade pick`. |
| `komrade session open`, `ls` | `komrade workspace open`, `list` for the workspace, and `komrade session` for one terminal in it. |
| `komrade session rm` | It ends the session, and leaves the workspace and its worktree, as it does today in a worktree that I adopted. `komrade workspace rm` removes the workspace. |
| `komrade stop` | Stays, inside a session, and drops me in the lobby. In a worktree that I adopted it removes the workspace. In one that I did not adopt it does what it does today. |
| `komrade machine pair`, `add`, `list`, `rm` | Stay. Adding a machine brings it into the fleet, both ways. |
| `komrade daemon`, `daemon install`, `menubar install` | Stay. `--orchestrator` goes. |
| `komrade start` | Stays, and starts a workspace. It made an issue of the old factory before. |
