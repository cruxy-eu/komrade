# Open questions

The first part lists the decisions that are still open, each with a recommendation where there is one.
The second part lists what was settled, newest first.
A document that depends on an open question links to it here.

## Still open

### About the target

These came up with the target architecture of 2026-12-11.
Each has a recommendation that the specs are written to, marked there as proposed.

#### The name of a mission

The objective that groups tasks is usually called a run.
In the control plane a run is one life of a daemon, so the word is taken.

**Recommendation: mission.**
It says what it is, and it fits a Komrade.
The crate is `komrade_orchestration` either way, so only the type and the commands carry the name.

#### The control plane over the mesh

The specs said that the control plane stays on one machine, and that daemons speak `komrade-protocol` to each other.
With a hub for each factory, a daemon needs of another one exactly what a client needs: to send an operation and to follow a live state.

**Recommendation: one protocol on two transports.**
Daemons speak the control plane to each other over the mesh, with the asking machine as the one who asks.
`komrade_mesh_protocol` then holds only pairing and how a stream is opened.
Every feature is reached the same way from a client and from another daemon, its wire types are tested once, and a hub that moves to another machine changes no code.

The other way, a protocol of its own between machines, keeps the two apart and lets the mesh carry something leaner than JSON.
It needs a second set of messages for every feature, and a mapping for each.

#### One trust list

Today trust goes one way: the machine that adds another one reaches it, and not the other way.
A hub must reach the machines that run its workspaces, those machines must report to it, and a session must be able to mail a Komrade that lives elsewhere.

**Recommendation: one trust list for the fleet.**
A machine is paired once, with a ticket, by any machine that is in.
Its key goes into the fleet directory, and every member trusts it.
A connection is still opened only where something is said, so nothing is paid for links that are not used.
What a factory may use of the fleet is a matter of placement, and not of trust.

Keeping trust one-way would need a pairing for each hub and each machine it uses, which ends in the same list after many more steps.

#### A mission belongs to one factory

A factory has several projects, and a piece of work can touch more than one.
A mission could belong to one project, or to the factory.

**Recommendation: a mission belongs to one factory, is kept at its hub, and may have tasks in several of its projects.**
The hub is the one writer of everything a factory keeps, for all of its projects, so there is one writer either way.
A task then names its project, because its dispatch makes a workspace there.
A Komrade belongs to one factory, so none coordinates across two.

#### Where reviews live

With one hub for each factory, the reviews and the marks of a change could live at the hub of its factory, or on the machine I review on.
The specs had recommended the second, before factories had hubs.

**Recommendation: at the hub of the factory of the change.**
That is what Tom said first: reviews belong to the machine the factory runs on.
A verdict then reaches orchestration in the same daemon, with no hand-over, and my reviews are there from whichever machine I sit at.
The cost is that I cannot write a review while that hub cannot be reached.

A change of a repository that no factory has belongs to no hub: it is reviewed on my home, as today.

#### The agent's own send-message tool

Claude Code has a tool with which a session sends a message to another one.
A hook can refuse a tool call with a reason that the agent reads, and can rewrite its input, and cannot answer the call itself.

**Recommendation: catch it, and say so.**
The hook hands the message to the Walkie Talkie when its recipient is an address, refuses the call, and gives as the reason that the message was sent, with its id.
An agent then needs no new habit, and what it sends is kept, delivered and recorded like all mail.
`komrade radio send` from the shell stays the way that works for every agent CLI.

The risk is that an agent reads a refusal as a failure and tries again.
The reason has to say plainly that the message went out, and the first build measures whether agents take it so.

#### Finding the clones a machine has

A machine has to find the clones and the worktrees that are there, such as `~/git/cruxy/komrade`, so that they are used and not cloned again.

Settled by Tom on 2026-12-22, for what is [now a project](#by-tom-on-2026-12-27): **a project has [a directory](domains/workspaces.md#its-directory) on each machine, and what is below it is what the machine finds.**
The worktrees there, those made later among them, are listed as [discovered](domains/workspaces.md#made-by-komrade-or-adopted), and I adopt the ones I want.
That holds for a worktree with a session in it too.
A repository that a machine has no clone of is [cloned](domains/workspaces.md#cloning-one) in the directory of its project.

Searching the home directory for clones is the other way.
It is slow, it finds what I do not want listed, and it is a scan, which these specs avoid.

#### What picks the machine

A workspace that says "anywhere" is bound to a machine by its hub.

**Recommendation: the first of these that leaves one machine.**
The machines that answer, that have the label when one is asked for, and that have room.
Among them, those that have a clone of every repository the workspace takes.
Among them, the one with the most room, and the hub itself when it is one of them.

Nothing moves afterwards: a workspace stays where it was bound.
This is one sans-IO function, so it is cheap to change once it is used.

#### A worktree whose record names two repositories

A workspace that is itself a worktree has [one repository](domains/workspaces.md), and one that is adopted today gets at most one.
Nothing refuses a record of such a workspace with two.

**Recommendation: refuse it as [a record that cannot be read](domains/workspaces.md#a-record-that-cannot-be-read), once it is known that no komrade wrote one.**
So the first step is to look at what adopting a worktree wrote in every version that kept workspaces.
Until then a refusal could make a record of today unreadable.

#### What is assumed of the main screen

Tom approved the [main screen](domains/hq.md) on 2026-12-26, from a page that he clicked through.
These parts of it he did not decide.
komrade is built on them until he says otherwise, and each is marked *Assumed* where it is specified.

| Assumed | Spec |
|---|---|
| The keys, as one table. `⌘L` leaves a session, and every key without `⌘` is typed into it. | [The keys](domains/hq.md#the-keys) |
| `W` opens a file whole and goes back. A selection ends when the file closes, a collapsed file is expanded, and a push goes back to the diff. | [The whole of a file](domains/hq.md#the-whole-of-a-file) |
| An issue gets a branch in its own repository alone. | [The smart input](domains/hq.md#the-smart-input) |
| An agent gets the text of the issue or the pull request as its first message, and I can switch that off. | [The first session](domains/hq.md#the-first-session) |
| When a workspace starts from my own words, an agent gets those as its first message, and nothing when they are one word. | [The first session](domains/hq.md#the-first-session) |
| The largest model of Claude is what Claude Code calls `opus`, and the fastest `haiku`. | [The first session](domains/hq.md#the-first-session) |
| A change is read only once Changes is in sight, and not while I work in a session of its workspace. | [Changes](domains/hq.md#changes) |
| A session is attached to once it was in front for a quarter of a second. | [Terminal panes](domains/hq.md#terminal-panes) |
| `⌥` types the character that the keyboard has there, and `esc` serves as Meta. | [Who gets the keys](domains/hq.md#who-gets-the-keys) |
| When it cannot be told whether the app is open already, its window opens all the same. | [One window](domains/hq.md#one-window) |
| "Refresh" and "Display options" in the menu bar are grey while something is open over the window. | [The menu bar](domains/hq.md#the-menu-bar) |
| Archiving and removing are offered for the clone of a project too, and the daemon refuses it. | [Archiving and removing a workspace](domains/hq.md#archiving-and-removing-a-workspace) |
| Closing the tab of a session asks first when a command is stopped or in the background there, and when the daemon does not say what runs. | [The tabs](domains/hq.md#the-tabs-of-a-workspace) |
| The question whether a session ends, which comes as I close a tab, takes no key for its first half second, and each key in that time makes it longer. | [Ending a session](domains/hq.md#ending-a-session) |
| A right click on a session in its card goes to it, and opens its menu. | [The tabs](domains/hq.md#the-tabs-of-a-workspace) |
| "Loading the tabs…" is said after 0.3 seconds, until the daemon said how the tabs are laid out. | [The tabs](domains/hq.md#the-tabs-of-a-workspace) |
| What I left in front in a workspace is written after 2 seconds and when the window closes, for the last 100 workspaces. | [The tabs](domains/hq.md#the-tabs-of-a-workspace) |
| A session that starts elsewhere comes into the first pane that has a session. | [The tabs](domains/hq.md#the-tabs-of-a-workspace) |
| `esc` lets go of a tab that I drag, and each side of a line between two panes keeps its share of the room when the window gets another size. | [Terminal panes](domains/hq.md#terminal-panes) |
| A workspace that is done keeps its place in the list when I look at it, for as long as it is selected. | [The inbox list](domains/hq.md#the-inbox-list) |
| The line of a session with no agent says how its terminal stands only when it does not run. | [Cards](domains/hq.md#cards) |
| A session whose directory is gone or out of reach says that, whatever its agent does. | [Cards](domains/hq.md#cards) |
| What the agents did counts for ten seconds after the stream of the sessions ended. | [Cards](domains/hq.md#cards) |
| Headings stay in one order, by name. Under a heading the order stays: what needs me, then the newest. | [The inbox list](domains/hq.md#the-inbox-list) |
| A folder that begins with a version starts from the branch `release/<version>`. | [The dialog](domains/hq.md#starting-a-workspace-and-a-session) |
| Display options has no button, and opens from the palette. So does a refresh. | [Display options](domains/hq.md#display-options) |
| The sources of the list are named only when one of them is not current. | [The inbox list](domains/hq.md#the-inbox-list) |
| The workspaces I opened last are first in the palette while nothing is typed, then the commands. They are not on top of the list. | [The palette](domains/hq.md#command-palette) |
| A question or a gate that is of no workspace has a card of its own at the top of `Inbox`. | [The inbox is a filter](domains/hq.md#the-inbox-is-a-filter) |
| In `Files`, folders come first and then files, each by name. `Changed` keeps the order of the patch, as the code does. | [Files](domains/hq.md#files) |
| `Files` starts with the folders expanded in which something changed. Going to Changes or away from it chooses between `Files` and `Changed` again. | [The files at the side](domains/hq.md#the-files-at-the-side) |
| The files of a worktree are the ones that git tracks: a new one is listed once it is added to git, a submodule is not, and at most 100,000 files and 8 MiB of paths are. | [The files of a worktree](architecture/control-plane.md#the-live-state-of-the-files-of-a-worktree) |
| In the Walkie Talkie, a safehouse that I have no part in is there to read alone, and has no "Reply". The tab of a workspace has it, also in mail between two agents. | [Reading a safehouse](domains/hq.md#reading-a-safehouse), [Answering in a safehouse](domains/hq.md#answering-in-a-safehouse) |

#### What is assumed of the Hotline and the Briefing

Tom chose [the two screens](domains/hq.md#the-hotline-and-the-briefing) with their names, and approved [their page](hotline-and-briefing.html) as a whole.
He found the Hotline of that page too busy after, and chose a calm list with the question next to it, which begins as a table now.
These parts of it he did not decide one by one.
komrade is built on them until he says otherwise, and each is marked *Assumed* where it is specified.

| Assumed | Spec |
|---|---|
| A question of which nobody says whether its agent stands still comes last. | [The order](domains/hq.md#the-order) |
| `T` opens the session of an asker that is in no workspace in my terminal. | [Questions](domains/hq.md#the-screen-of-the-questions) |
| An answer leaves after 8 seconds, and can be taken back until then. | [Taking an answer back](domains/hq.md#taking-an-answer-back) |
| An answer that the daemon refuses puts its question back, and a toast says why. | [Taking an answer back](domains/hq.md#taking-an-answer-back) |
| The first 16 lines of the code of a question show, and `Space` shows all. | [The Briefing](domains/hq.md#the-briefing) |
| A question is deleted only from where I see it in `Decided`: not in the table, and not on a row of `Open` whose question ended while I was there. | [Deleting a question](domains/hq.md#deleting-a-question) |
| A question cannot be deleted from HQ while another answer to it is written or on its way. | [Deleting a question](domains/hq.md#deleting-a-question) |

#### What is assumed of the stamps

What Tom decided about stamps is [settled](#by-tom-on-2026-12-29).
These parts of it he did not decide.
komrade is built on them until he says otherwise, and each is marked *Assumed* where it is specified.

| Assumed | Spec |
|---|---|
| The letters `O`, `R`, `W` and `K`. He named the others, but for `P`. | [The keys of the stamps](domains/hq.md#the-keys-of-the-stamps) |
| Prove it is taken with `P` alone, and has no way on the ring. | [The keys of the stamps](domains/hq.md#the-keys-of-the-stamps) |
| The sentence that the agent reads for each stamp but Test. Prove it asks for evidence, and changes nothing. | [Stamps](domains/reviewing.md#stamps) |
| A place has one stamp at most that was not sent, and my words stay when another one takes its place. | [Stamps](domains/reviewing.md#stamps) |
| One word on Rename is the name I want. | [Stamps](domains/reviewing.md#stamps) |
| Delete reads Put back when every line it is on was taken out. On old and new lines at once it is about those that are there now. | [Stamps](domains/reviewing.md#stamps) |
| Delete resolves itself once nothing stands in its place, Put back once its lines are back, and Keep with what it was sent with. Every other stamp waits for its agent, or for me. | [Stamps](domains/reviewing.md#stamps) |
| A stamp on a name goes along to the new name. When its place is not clear, it is outdated and goes to no other word. | [Where a thread sits](domains/reviewing.md#where-a-thread-sits) |
| `⇧T` sends what was not sent in the whole workspace, as one question to it for each change, and code is shown short in it. | [Sending stamps](domains/reviewing.md#sending-stamps) |
| Keep by itself is not sent. | [Sending stamps](domains/reviewing.md#sending-stamps) |
| When the letters are the stamps': with a marked line, a selection or the ring, and `V` only with the last two. | [The keys of the stamps](domains/hq.md#the-keys-of-the-stamps) |
| How the marked line looks and what ends it. No key moves it, and a click on a stamp chooses that stamp. | [The marked line](domains/hq.md#the-marked-line) |
| A selection ends when a push changes its lines, where it went to the nearest ones. | [Files](domains/hq.md#files) |
| `⏎` keeps my words on the code and `esc` leaves them as they were. Going elsewhere keeps them. | [The marked line](domains/hq.md#the-marked-line) |
| The colours of the stamps, and the letter `C` for words alone. | [Stamps on the code](domains/hq.md#stamps-on-the-code) |
| The right button on the selection is about that, and elsewhere it is a click first. | [The ring](domains/hq.md#the-ring) |
| The selection or the mark stays after a stamp, until `esc`. | [What a stamp is on](domains/hq.md#what-a-stamp-is-on) |
| A stamp is on one piece of one file, and not over several hunks. | [What a stamp is on](domains/hq.md#what-a-stamp-is-on) |
| `U` and `⌫` resolve a stamp that was sent. | [The keys of the stamps](domains/hq.md#the-keys-of-the-stamps) |
| `P`, `U`, `C` and `V` lie in a row under the ring, and are no way on it. | [The ring](domains/hq.md#the-ring) |
| A press is short when I let go before the ring is drawn. Left open, the mouse chooses what it is on, and at an edge there is always room for the widest word. | [The ring](domains/hq.md#the-ring) |
| No ring opens on a row whose stamp was sent, as that does not change. | [The list of stamps](domains/hq.md#the-list-of-stamps) |
| In the list of stamps a stamp is changed through the ring, and not by its letter. The tree says how many of a file were not sent. | [The list of stamps](domains/hq.md#the-list-of-stamps) |
| Going to the code of a row closes the list. The words of a stamp that was sent do not change. | [The list of stamps](domains/hq.md#the-list-of-stamps) |
| Stamps go to the workspace unless I pick a session next to "Send", and that counts until the session is gone. | [The list of stamps](domains/hq.md#the-list-of-stamps) |
| What I say stays on the Mac, and macOS's own dictation hears it. | [Voice](domains/hq.md#voice) |
| Resolved stamps stay in the list under a folded line, with who did it. Opening one again makes a new stamp that names it. | [The list of stamps](domains/hq.md#the-list-of-stamps) |
| "Why?" and "Prove it" are answered in the mail, and a stamp that the agent did not do stays open, with why in the mail. All of it is one reply. | [What an agent does with stamps](domains/reviewing.md#what-an-agent-does-with-stamps) |
| An agent resolves with `komrade stamp resolve`, by the number of the stamp in its review log, and only what was sent to it or to its workspace. | [What an agent does with stamps](domains/reviewing.md#what-an-agent-does-with-stamps) |

#### A key for the ring

The right button opens [the ring](domains/hq.md#the-ring) for now, and Tom thinks about a key for it.
Until then a line without a selection needs the mouse.

#### What is assumed of projects

Tom settled on 2026-12-27 that [a factory has projects](#by-tom-on-2026-12-27).
These follow from it, or were proposed to him, and he did not decide them.
komrade is built on them until he says otherwise, and each is marked *Assumed* where it is specified.

| Assumed | Spec |
|---|---|
| In a project of several repositories a workspace always has its outer directory, also with one repository in it, so that another can join and nothing moves. In a project of one repository the directory of the workspace is the worktree itself. | [Its layout](domains/workspaces.md#its-layout-on-disk) |
| A repository cannot join a workspace whose directory is a worktree itself: an adopted worktree, or one made while its project had one repository. It is refused, and nothing on a disk is moved. | [Adding a repository](domains/workspaces.md#adding-a-repository) |
| A factory has no directory. | [Factory](domains/workspaces.md#factory) |
| An address names the project and not the factory, so the name of a project is unique in the fleet, and so are its aliases. A factory may be called as one of its projects. | [Addresses](architecture/addresses.md) |
| The hub belongs to the factory, and all of its projects have that one. A project goes to another factory only when both have the same hub. | [Hub](domains/fleet.md#hub) |
| A factory is removed only when it has no project and no Komrade left. | [The CLI](cli.md#factories) |
| Missions, the board and who works it belong to the factory, over all of its projects, and a task names its project. | [Orchestration](domains/orchestration.md) |
| A workspace that a dispatch makes may be in another project than the workspace it was dispatched from. | [Workspaces](domains/workspaces.md) |
| The journal trigger of a Komrade matches what is of its factory, and what is of none. | [What wakes it](domains/komrades.md) |
| The home of a Komrade need not be the hub of its factory. | [Komrades](domains/komrades.md) |
| What is of no factory is in HQ's list under "All factories" alone. | [The switch](domains/hq.md#the-switch-of-factories) |
| HQ starts on "All factories", and has no switch while there is one factory. | [The switch](domains/hq.md#the-switch-of-factories) |
| "Add <repo>" is not offered where it would be refused, and a repository with no changes yet has a line on the card. | [The tabs](domains/hq.md#the-tabs-of-a-workspace), [cards](domains/hq.md#cards) |

#### The instructions of the repositories

An agent starts in the directory of its workspace.
In a project of several repositories that is the directory above the worktrees, and the instructions that a repository gives its agents, such as its `AGENTS.md`, are one level below it.
An agent CLI that reads them where it starts does not find them there.

How an agent gets them is open, and nothing here is designed for it.
It is due with [step B1](plan.md#b1-hooks-and-status), which starts the first agent.

By its documentation, Claude Code reads the instructions of a directory below the one it started in once it works on a file there, so for it the question is mostly answered.

#### One word as a first message

`claude update` is a command, and Claude Code does not document that `claude -- update` is a prompt.
Until somebody tried that by hand, a first message of one word is refused before anything is made, and so is a brief of `komrade agent claude`.
Empty lines after the word may do as well, which is to be tried in the same way.

[`start-workspace-with-session`](architecture/control-plane.md#starting-a-workspace-with-its-session) refuses such a message only once the workspace is made, because the sessions say it and they are asked second.
HQ and `komrade workspace start` send none: one word is a name to them, and the agent is told nothing.

#### Blocked until a granted command ends

Claude Code says when it asks for a permission, and when all the tools that it ran next to each other are through, and nothing when I grant one.
So a session shows blocked while a command runs that I granted, and while a slower one next to it does, for as long as that takes.

Four smaller gaps are of the same kind.
A prompt of which Claude Code does not say that a subagent asks, as for the network, holds the session blocked until the agent itself goes on.
A subagent in the background that I stop may leave the session working until my next prompt.
A subagent that is ended while it waits for me counts as blocked for as long as another one works on.
A subagent that runs several tools next to each other shows as working once one of them ends, also while another waits for my permission.

**For now it is shown so.**
A hook on every `PreToolUse` would not help, because it runs before the permission is asked, and it changes what Claude Code does in plan mode.
tmux 3.9 reads what a program says of itself, which may close the gap once Claude Code says it.

#### Where a free session that needs me shows

A free session is on no card yet, so one whose agent is blocked or waits for me shows only by its name, in the line below the list of HQ.
It has no sign there, and is not in `Inbox`.

**Recommendation: with the cards of the free sessions.**
Then it has a sign and a place in `Inbox` as a workspace has.
Until then the name in the line is enough.

#### How a place is reached

The main screen shows workspaces, and has no rows for the Walkie Talkie, the board, the Komrades, the journal and the fleet, which stood on top of the sidebar before.

[The Hotline and the Briefing](domains/hq.md#reaching-them) have one word above the list and keys of their own, because I go there all day.
This is about the others.

**Recommendation: from the palette, and with a key of its own once one is used daily.**
The list stays what it is, and what waits for me from any of them is in `Inbox`.
The Walkie Talkie, the first place, is built that way.

#### One question over everything

`⌘J` could lay one question over whatever I do, a session too, and give me back my cursor after the answer.
Without it the way from a session is `⌘L` `G` `H`, or the palette.

**Recommendation: later, and only when it is missed.**
The [screen of the questions](domains/hq.md#the-screen-of-the-questions) is used first.
A third way to answer the same question has to earn its place.

#### Allowing a command without its terminal

A session that is blocked on a permission is on [Questions](domains/hq.md#what-is-answered-in-its-terminal), and I answer it in its terminal.
A hook of Claude Code can answer such a prompt, so HQ could.

**Recommendation: later, after two things.**
First a trial: it is not documented what the terminal shows while the hook waits, and what happens when I answer in both places.
Then who may allow: an agent that drops its token [counts as me](architecture/agents.md#who-asks), so it could allow itself what it wants to run.
Until then HQ shows the command, `⏎` allows nothing, and `T` goes to the terminal.

#### Answers as rules

An answer could become a rule that komrade remembers, so that I am not asked the same again.

**Recommendation: not in the first version.**
"You decide" tells an agent not to ask that again, and what holds for a project belongs in the instructions of its repository, where I read and change it.
A rule that komrade keeps would be a second place for the same.

#### An agent that goes on by itself

An agent may [name a time](domains/questions.md#a-question) and say what it does then when I did not answer.

**Recommendation: yes, for what can be turned round.**
Never for a permission, a gate or something final: that an agent went on with a question that it called final is refused.
It is then shown as something that went on without me, and I can turn it round.
What is open is who holds the agent to it: komrade knows only what the agent says of its own question.

#### What a session may ask for

An agent proves its session with [every command](architecture/agents.md#who-asks), so each feature could decide by it.
[The specs say](architecture/agents.md#who-asks) that a session may not act as another address, give a verdict in review or change the fleet, and that it adds a repository to its own workspace alone.
Nothing refuses the following yet, and an agent may rely on it today:

- To declare, change and remove a factory or a project, and to add and remove a machine.
- To start, end or rename another session, to read its screen and to attach to its terminal.
- To archive, remove, rename or add a repository to a workspace that is not its own, and to remove a worktree that is nobody's.
- To have review look again, and to mark a change as read or unread.
- To report what the agent of another session does.
- To run any of these when its session is not proven, and then as me.

**Recommendation: refuse to a session what the specs name, one feature at a time, and leave the rest.**
An agent that [works for me on other workspaces](domains/orchestration.md) starts and ends them, and the journal now says that it did.
The last one is refused last: an agent that komrade did not start would lose every command.

#### Issues of a forge

The dialog that starts a workspace takes the number or the link of an issue, or words of its title.
komrade keeps no issue, and [tasks from a tracker](plan.md#d7-tasks-from-a-tracker) come much later.

**Assumed: review looks it up, as one operation over the adapters of its forges, and keeps nothing of an issue.**
Review is what speaks to the forges already, with their hosts, their access and whether they are switched off.
An issue is then looked up when I type it, and is not known without its forge.
A task that is linked to an issue stays the matter of orchestration.
It is built so with [step H5](plan.md#h5-the-smart-input).

#### The name of a workspace across hubs

The hub of a factory hands out the names of the workspaces of its projects, so a name is unique because one machine gives it.
`komrade factory move` takes a factory to another hub.

**Recommendation: a factory moves with everything it keeps, the retired names among them, and only while its old hub can be reached.**
The old hub hands over, and is the hub no more once the new one confirms.
Until then nothing is named.

A hub that is lost for good is another matter: its factory is declared again on another machine, and what its machines still run is adopted there.

### About review

These are from the first plan, and belong to [the review track](plan.md#the-review-track).

#### The changes below mine

Does a stack also list the changes below a session's own, down to the default branch, when I have no session for them?

**Recommendation: yes, the ones on the path down to the root, and no others.**
A position such as `2/4` only means something when the stack is whole.
What a change builds on is what I need to judge it.
They are listed with the reason [below](domains/changes.md#inbox), drawn dimmer, and never unread, so they add no work.
The other children of a change below mine are not listed: they are someone else's branch of the tree.

Tom decided since that an item of the inbox is a session or a worktree of mine, with its stack under it.
So a change below mine is listed under my row, with its position in the stack, where a forge delivered its pull request.
On 2026-12-07 he decided that a change with no checkout has an item too: one that is listed in the stack of an item is listed there and nowhere else, and one that is in no such stack is listed [in the group of its repository](domains/changes.md#a-change-with-no-checkout).
A change below mine has a read state like any other, so "never unread" no longer holds for it.
GitHub's feed brings the pull requests that concern me alone, so one below mine that someone else opened is not known.

#### Where `fetch_ahead` is set

Review fetches the heads of a few unread changes ahead of time, 10 until someone sets it: that is [settled](#by-tom).
Where is that number set?

**Assumed: in `[review]` of the global configuration, as `review.fetch_ahead`**, next to `review.pull_request_limit`.
The daemon reads it when it starts and hands it to review, which decides how many heads it asks its clones for.
[The data-flow page](review-data-flow.html) recommended this, in its choice G.

Tom leaned to the other place: with the git clones, as a setting of [review's own clones](domains/changes.md#reviews-own-clone).
Review would then name the unread heads, the one that changed last first, and the clones would fetch as many as their setting says.

#### The session of a pull request

Settled: the sessions are attached to the row of their worktree.
The daemon states the workspaces, the worktrees that nobody adopted and their sessions as [rows](domains/changes.md#what-the-workspaces-state), and review follows that source.
With [the features of phase A](plan.md#a5-the-feature-and-the-host), `workspaces` states the rows and `sessions` the sessions under them, and `T` opens the session.
Nothing reads the git state of a worktree for it.

#### Where the convention for agents is written

An agent is followed through a draft pull request: it opens one when it starts, and pushes as it goes.
Where does an agent learn that?

**Recommendation: in the instructions each repository gives its agents, such as its `AGENTS.md`, and nowhere in komrade's code.**
komrade shows a draft like any pull request, and needs nothing else.
An agent that does not follow it is not in the inbox until it opens a pull request.

#### What others wrote on a forge

A pull request can have comments and reviews of other people, written on the forge.
komrade writes none there.

**Recommendation: show them in the timeline of the overview, as the forge's, and never in the diff.**
They are part of what a forge knows, like the description.
Threads in the diff are komrade's own, so the two are never mixed up, and nothing has to be answered on a forge.

#### Pull requests from forks

A pull request from a fork has its head branch in another repository, so no base in this one names it, and its branch can have the name of one of mine.

**Recommendation: leave it out until it is needed.**
The repositories here are worked on with branches, not forks.
The dialog that starts a workspace shows one with its title, and says that its branch is not checked out.
Its diff would be no problem: a forge keeps the head of every pull request in the repository it merges into.
What is open is how it is named, since a change is a repository and a branch.

#### Syntax highlighting

Which highlighter colours the code, and where does it run?

**Recommendation: the highlighter of `gpui-component`, in the view of `komrade_hq_change`.**
Colouring is drawing, not a decision, so it needs no place in the state.
It is looked at again if a large split diff becomes slow.

#### Rebinding keys

Can I change which key runs a command?

**Recommendation: not in the first versions.**
A keymap is data of its feature, in the words of `komrade_hq_shell`, so a file can replace it later without a change to a command.

#### One review for a whole task or stack

A review is about one change.
A task can produce a stack of three changes, and I may want to approve all three at once.

**Recommendation: keep a review about one change, and let one gesture finish several.**
A verdict has to name the state it was given on, and three changes have three states and three diffs.
Threads are anchored to the lines of one change.
What I want is to press approve once: HQ can offer "approve the stack" as one operation that finishes a review on each change of it, all or none.
Orchestration then hears one verdict for each change, and decides about the task itself.
It is due with [step D5](plan.md#d5-review-closes-the-loop).

### For later

#### A bot for GitHub's webhooks

GitHub's adapter asks, because komrade uses no webhook of GitHub.
Tom: "Maybe later I will create a bot that listens to webhooks, but right now let's not."

**Recommendation: nothing now.**
Such a bot would fill the same contract as the adapter that asks, so review would not change.

#### Forgejo's webhooks and a laptop

A Forgejo at home sends its webhooks straight to the daemon.
A laptop sleeps and leaves the house, and a delivery sent then is lost.

**Recommendation: straight to the daemon, healed by asking when HQ starts to follow and when I press refresh.**
A small receiver at home that is always on would lose none, and is worth building only if this bites.
It is due with [step 28](plan.md#28-forgejo).

## Settled

### By Tom, on 2026-12-29

These were decided over [the page of the two screens](hotline-and-briefing.html), and what Tom did not decide of it is [assumed](#what-is-assumed-of-the-hotline-and-the-briefing).

| Decision | Reason | Spec |
|---|---|---|
| What waits for my answer has two screens: a list, and the Briefing shows one question at a time. | Tom named both. | [The Hotline and the Briefing](domains/hq.md#the-hotline-and-the-briefing) |
| `Hotline` is one more word above the list, next to `Inbox`, and leads to both screens. Nothing else changes on the main screen. | Tom approved it with the page. | [Reaching them](domains/hq.md#reaching-them) |
| A question to me that is hard to answer goes back to its asker, before I see it. | Tom approved it with the page. | [`komrade ask`](cli.md#what-agents-ask-me) |

These are about stamps, and what Tom did not decide of them is [assumed](#what-is-assumed-of-the-stamps).

| Decision | Reason | Spec |
|---|---|---|
| A stamp is a comment of my draft. Stamps are gathered, and sent together with `⇧T`. | Tom, when he was told so: "perfect". | [Stamps](domains/reviewing.md#stamps) |
| An agent does what a stamp asks and marks it resolved. No stamp has an answer of its own. | Tom: "they just need to fix it and I will see the code updated". | [What an agent does with stamps](domains/reviewing.md#what-an-agent-does-with-stamps) |
| Dictation hears English. | Tom speaks English to agents. | [Voice](domains/hq.md#voice) |
| `D` is Delete, `M` Move, `B` Bad, `T` Test, `U` Undo and `V` Voice. | Tom named them: a key says what it does. | [The keys of the stamps](domains/hq.md#the-keys-of-the-stamps) |
| Test asks whether this is tested, and for tests when they are needed. Prove it stays next to it. | Tom: "Is this tested? Write tests for it if needed", and "prove it is nice too". | [Stamps](domains/reviewing.md#stamps) |
| With something selected a stamp is on the selection, and otherwise on the line I click. | Tom: "stamping a line is just when you click a line. if you selected something then you annotate a selection". | [What a stamp is on](domains/hq.md#what-a-stamp-is-on) |
| The ring is one thin band with icons and keys, and the word is there only for the chosen one. The right button opens it, and `Z` does not. | Tom chose it from three looks. | [The ring](domains/hq.md#the-ring) |

These are about [the questions](domains/questions.md).

| Decision | Reason | Spec |
|---|---|---|
| A question is kept as soon as it is asked, and with what was answered once it is over, until I delete it. A permission never is. | Tom: questions are not to be lost, decisions stay, and whether an agent may run a command is none. | [What is kept](domains/questions.md#what-is-kept) |
| A question may refer to pull requests and to a ticket, all of them optional, and its project is that of its workspace. The daemon fills in the pull requests, and an agent names the ticket. | Tom approved optional refs. | [What it refers to](domains/questions.md#what-it-refers-to) |

### By Tom, on 2026-12-28

| Decision | Reason | Spec |
|---|---|---|
| `alacritty_terminal` is the terminal emulator of HQ, and gpui draws its grid with an element of komrade's own. | Its core is a state machine that fits a sans-IO crate, and its licence is Apache-2.0. | [A terminal in HQ](architecture/fleet.md#a-terminal-in-hq) |
| The window I am in always fits: a session has the size of its tab while HQ is in front, and HQ gives up its say when it is behind. | Tom decided. | [Terminal panes](domains/hq.md#terminal-panes) |
| tmux's status line is shown in the tab for now. | Tom decided. | [Terminal panes](domains/hq.md#terminal-panes) |
| The daemon keeps how the tabs of a workspace are laid out, with the workspace and in the archive, and every HQ shows the same. Which tab is in front is of each HQ, which remembers it in a file of its own. | Tom decided. | [Its tabs and panes](domains/workspaces.md#its-tabs-and-panes) |
| A turn that failed has a red dot and the word `failed` in red, and needs me as a blocked one does, until I looked at its session. | Tom decided. | [Cards](domains/hq.md#cards) |
| komrade does not support Codex. | Tom does not use it. | [B1](plan.md#b1-hooks-and-status) |

### By Tom, on 2026-12-27

The decision of 2026-12-11 that "a factory is the one concept where there were projects and factories" is replaced.
These specs had recommended it, and had not said what it costs: work on several projects that belong together had no name, and neither had whoever works on all of them.
Where one of the older tables says that a factory has a directory, repositories, codes, a default set, folders or workspaces, it is the project now.

| Decision | Reason | Spec |
|---|---|---|
| A factory has projects, and a project has one repository or several. A workspace belongs to one project, and has a worktree for each repository, on one branch name. | Tom: "Factory has Multi-repo Projects and Komrades (employees)". | [Factory](domains/workspaces.md#factory), [project](domains/workspaces.md#project) |
| A project has what the factory had: its directory on each machine, its repositories with their codes, the default set and the folders. | It follows from the row above. | [Project](domains/workspaces.md#project) |
| A Komrade belongs to one factory, and can work on all of its projects. | Tom: "and factories own the komrades". | [Komrades](domains/komrades.md) |
| The dialog that starts a workspace selects a project, listed under its factory. | Tom: "i should be selecting a "project"". | [The dialog](domains/hq.md#starting-a-workspace-and-a-session) |
| The project and the folder are one input of that dialog, which holds one path, as the headings do: `platform/0.19`. | Tom: "The create workspace Project / Folder inputs -> should be one input". | [The project and the folder](domains/hq.md#the-project-and-the-folder) |
| The dialog has no choice of repositories: a new name takes the default set of the project, and a pull request, an issue or a branch that exists starts in its own repository. | Tom: "I am not going to be "selecting" repositories. I just work from kp." | [The dialog](domains/hq.md#starting-a-workspace-and-a-session) |
| Another repository of the project can join a workspace later, on its branch: from the "+" of the tabs, and as an operation and a command, so that an agent can do it too. | Tom decided. | [Adding a repository](domains/workspaces.md#adding-a-repository) |
| Only what a release wrote is kept readable. What a build of `main` wrote in between may change its form, with no reader of the old one and no migration. | Tom runs `v0.1.0`, and installs nothing until everything is finished. | [The archive before phase B](plan.md#the-archive-before-phase-b) |
| HQ has a switch of factories on top of the sidebar, which the list, the inbox and the search follow. The palette searches everything. | Tom approved it with the page. | [The switch](domains/hq.md#the-switch-of-factories) |
| The headings stay the project and the folder, in one path. | Tom approved it with the page. | [Headings](domains/hq.md#headings) |

### By Tom, on 2026-12-26

These were decided over the page of [the main screen](hq-main-screen.html), and what Tom did not decide of it is [assumed](#what-is-assumed-of-the-main-screen).
Where one differs from a row of the tables below, it holds.

| Decision | Reason | Spec |
|---|---|---|
| HQ is one main screen: the list of workspaces, the open workspace as tabs, and its files at the side. | Tom: "great. you save this design somewhere and start implementing it". | [HQ](domains/hq.md) |
| A workspace is a card that is always drawn as one, with its pull requests and their checks, and a line for each session. Factory and folder are one heading, and no line runs from it to its cards. | Tom decided, over several versions of the list. | [Cards](domains/hq.md#cards), [headings](domains/hq.md#headings) |
| `Inbox` is a filter on the list, and no screen. | Tom approved it with the page. | [The inbox is a filter](domains/hq.md#the-inbox-is-a-filter) |
| Every heading has a "+" that starts a workspace there. | Tom: "There should be a + in every section (project/folder". | [Headings](domains/hq.md#headings) |
| A heading can be selected, and `N` starts a workspace in it. | Tom: "i should also be able to select headings (so that i can press `n` and do new workspace in there)". | [Selection](domains/hq.md#selection) |
| No key goes to the next or the previous file. | Tom: "you can get rid of the next file previous file thing i don't use it". | [The keys](domains/hq.md#the-keys) |
| Sessions and Changes are tabs, and tabs can be dragged into panes. | Tom decided. | [Tabs](domains/hq.md#the-tabs-of-a-workspace), [panes](domains/hq.md#terminal-panes) |
| The palette and the hotkeys stay, and keys are not named all over the screen. | Tom decided. | [The palette](domains/hq.md#command-palette) |
| "Changed in" starts on "Any time", so every workspace is in the list. It revises the last week of 2026-12-07. | Tom wants every workspace visible. | [Display options](domains/hq.md#display-options) |
| The dialog that starts a workspace takes GitHub alone for now, and no other tracker. | Tom decided. | [The smart input](domains/hq.md#the-smart-input) |

### By Tom, on 2026-12-11

These were decided while the target architecture was drawn.
Where one differs from a row of the older tables below, it holds, and [what they replace](#what-these-replace) lists those rows.

| Decision | Reason | Spec |
|---|---|---|
| The core unit is the workspace, and it is addressable. What was called the workspace, the stores, is renamed. | Tom: "Workspace is a great name. We'll need to rename komrade's current workspace but that is fine." | [Workspace](domains/workspaces.md#workspace), [addresses](architecture/addresses.md) |
| Machines are abstracted away. Placement is automatic, or on a machine I name. | Tom: "I actually want to have machines abstracted away, but I guess scheduling could be automatic or on a specific machine." | [Placement](domains/fleet.md#placement) |
| The UI shows no machine labels. The sidebar hides machines, or groups by machine. | Tom: "I don't like the labels minipc everywhere in the UI. I prefer the possibility to a) not see the machines, b) group by machines." | [HQ](domains/hq.md) |
| A Komrade is a persistent persona, and there are no agent definitions. | Tom: "I like the idea of persistent personas", "nowadays skills are more important than agents". | [Komrades](domains/komrades.md) |
| A Komrade is not tied to one factory. | Tom: "I don't think Komrades should be tied to one factory." | [Komrades](domains/komrades.md) |
| Full orchestration: missions, tasks, dispatches and gates. The Walkie Talkie is the mail between agents, and a safehouse is a thread. | Tom: "Yes, full orchestration.", "Safehouses are threads." | [Orchestration](domains/orchestration.md), [the Walkie Talkie](domains/walkie-talkie.md) |
| A factory is the one concept where there were projects and factories. It runs on one machine, where its state lives, and its workspaces run on any. So there are several hubs. | Tom: "keep things simple and put it as one thing: Factory", "the factory is where the state lives for that project", "I guess this means we have multiple hubs?" | [Factory](domains/workspaces.md#factory), [hub](domains/fleet.md#hub) |
| Not every factory orchestrates: it is on for each factory. Issues and the board are redone as tasks and dispatches. | Tom: "not every factory to have automatic orchestration, so that needs to be configurable." | [Who works a board](domains/orchestration.md) |
| A task is komrade's own, and may be linked to an issue in Linear or on GitHub. | Tom: "tasks can integrate with Linear/GitHub, right? Or be local?" | [Where a task comes from](domains/orchestration.md#where-a-task-comes-from) |
| The event stream is a kept journal of facts, in sans-IO crates, as issue 111 describes. | Tom: "a kept journal of facts with sans-io crates, something like described in issue 111." | [The journal](domains/journal.md) |
| The session picker, the menu bar item and the CLI for sessions are kept, and rebuilt on the new model. The picker still lists what has no session, and starts one for it. | Tom chose them, and: "my session picker also works on things without a session, so I can start sessions for worktrees, that stays?" | [Session](domains/sessions.md#session), [the CLI](cli.md) |
| tmux stays the runtime, and HQ gets a terminal, so that I need no terminal window for each session. | Tom: "Can we integrate the terminal inside the UI so I can stop managing a lot of Alacritty windows?" | [A terminal in HQ](architecture/fleet.md#a-terminal-in-hq) |
| A session is a terminal, and an agent is what may run in it. A workspace exists with no session. | Tom: "an agent session wraps a normal session with an agent", "I also need to access my own terminal", "yes perfect, so then in the UI we can see it as a terminal session". | [Session](domains/sessions.md#session), [agent](domains/sessions.md#agent) |
| A workspace has one worktree for each repository, which may carry a stack. HQ reviews every layer, from git. | Tom: "if I can review the stack in HQ with a single worktree per repo in a workspace, that is fine." | [A stack in a workspace](domains/workspaces.md#a-stack-in-a-workspace) |
| Sessions show the status of their agent in the sidebar. komrade installs hooks, which also carry the Walkie Talkie. | Tom: "I also want to have the status of the agents/sessions in the sidebar", "we also install our walkie talkie hooks". | [Agents, hooks and status](architecture/agents.md) |
| Much more of komrade is sans-IO, held by `xtask`, and set up as gaslightmq is. | Tom: "I want to have a lot more sans-io with xtask validation that sans-io crates stay sans-io. So design crates around sans-io", "have a look at my gaslightmq project, I liked how it was set up there". | [Crate layout](architecture/crates.md) |
| Errors follow gaslightmq's rules, and `exn` goes. | Tom: "exn is not necessary." An error is then plain data: it compares in a test of a sans-IO core, and it crosses a wire. | [Errors](guidelines/errors.md) |
| No Kubernetes: its model, through kibernetika, and none of its runtime. | Tom: "I don't want my laptop to be a Kubernetes node." | [Fleet](domains/fleet.md) |
| One machine first: the model, status and mail, the journal, orchestration, Komrades, and the fleet last. | Tom chose it. | [The plan](plan.md#phases) |
| `sessions` is a feature of its own, next to `workspaces`, and not a part of it. Its three crates, `komrade_sessions_api`, `komrade_sessions_server` and `komrade_sessions_client`, are reused and grow, over `komrade_session` and `komrade_machine`. Hooks, status, the terminal and `komrade_agents` belong to it. | Tom decided. The crates are fine-grained, and a session lives without a workspace. | [Sessions](domains/sessions.md), [crate layout](architecture/crates/sessions.md) |
| A session can live without a workspace: in a workspace, in the home of a Komrade, or free, in a plain directory. The lobby is such a session of komrade's own. | Tom: "free sessions will usually just be terminal sessions". | [Its place](domains/sessions.md#its-place) |
| A free session has no address and gets no mail. An agent can run in one, with a status, and nobody can write to it. | Tom decided. | [The free session](domains/sessions.md#the-free-session), [addresses](architecture/addresses.md) |
| Each session is a tmux session of its own, named after its address with the factory first, `komrade/fix-inbox/claude` for `claude@komrade/fix-inbox`, and not a window of one tmux session for each workspace. Two panes of HQ on two windows of one tmux session would fight over its current window, and `C-b s` lists every session sorted by factory and workspace. | Tom decided. | [Session](domains/sessions.md#session), [tmux](architecture/fleet.md#tmux) |
| The stores of a daemon are the archive: `komrade_archive`, `komrade_archive_sqlite`, `ArchiveContext`, `SqliteArchive` and `archive.db`, to which a daemon moves `workspace.db` once. | A workspace is now the core unit, so the stores needed another name. The archive is where a komrade keeps what it must not lose. Tom chose it. | [The archive](domains/reviewing.md#the-archive), [the archive context](architecture/crates/archive.md#the-archive-context) |

### By Tom, on 2026-12-22

| Decision | Reason | Spec |
|---|---|---|
| No worktree is adopted by itself, not even one with a session in it. The ones a machine finds are listed as discovered, each with Adopt. | Tom: "Worktrees are not adopted automatically." | [Adopting](domains/workspaces.md#made-by-komrade-or-adopted) |
| A session that comes along when a worktree is adopted keeps the name of its running tmux session until its terminal is started again. | Tom decided. | [Its place](domains/sessions.md#its-place) |
| Adopting a worktree takes a name. | Tom: "When adopting a worktree, we should be able to set a name." A directory may have a name that no workspace can have. | [Its name](domains/workspaces.md#its-name) |
| A factory has a directory on each machine: one that I select, or one that komrade makes. Everything below it is that factory's. Two factories may share a repository. | Tom: "it can figure it out by the directory." It revises "a factory names repositories, never directories". | [Its directory](domains/workspaces.md#its-directory) |
| A missing repository is cloned from its real URL: the one I named it by, or the `origin` of a clone that was seen, without credentials. Otherwise from one in the form of my other clones from that host, and otherwise over SSH. A clone never asks for anything, and a failure says which machine's keys were used. The fleet directory keeps the URL, and the identity of a repository stays its host, owner and name. | Tom decided. | [Cloning one](domains/workspaces.md#cloning-one) |
| The default set of a factory is set with `--default <repo>` on `komrade factory add` and `set`, and `--no-default` goes back to every repository. A repository named there that the factory lacks becomes the factory's. | Tom decided. The clones in a new factory's directory are not found yet when it is declared, so refusing one that is not known would keep me from naming it. | [The default set](domains/workspaces.md#the-default-set) |
| The directories between a factory's and a worktree are its folders. They group its workspaces and are part of their address: `platform/0.19/main`. | Tom: "kp/0.19, kp/0.20 are generated automatically as the grouping, and should be part of the same factory." | [Folders](domains/workspaces.md#folders) |
| A worktree that I delete by hand does not come back by itself. Only what was cut off when a daemon ended is finished. The workspace stays listed without its directory, until I archive or remove it. | Tom decided. I deleted it on purpose. | [What was cut off](domains/workspaces.md#what-was-cut-off) |
| Archiving or removing a workspace refuses when an ignored directory of a worktree holds another git repository or worktree, and names its path. Other ignored files go without asking. When I agree to lose the work of that worktree, everything in it goes. | Tom decided. Agents make worktrees below `.claude/worktrees`, and git says nothing of them. | [The life of a workspace](domains/workspaces.md#the-life-of-a-workspace) |
| A branch is safe to archive or remove when its forge says that its pull request was merged at exactly the commit that is checked out. Commits after it refuse. Offline, what the forge last said counts, and a merge that komrade never heard of refuses. | Tom decided. He squash-merges, and once the remote branch is gone and pruned, the original commits are on no remote. | [The life of a workspace](domains/workspaces.md#the-life-of-a-workspace) |
| No `[projects.<name>]` is turned into a factory. I declare each factory, and it is kept in the archive, in SQLite. | Tom: "remove the automatic conversion of project tomls to factories. i think they should also live in sqlite". | [Step A3](plan.md#a3-the-fleet-of-one) |
| `komrade-daemon` stays, as `komrade_daemon`, and no `komrade_host` replaces it. | It does that job already, and it carries the old factory until step D6. Tom left the choice to these specs. | [Step A5](plan.md#a5-the-feature-and-the-host) |
| The git parts of `komrade_machine` are not moved in step A4. Each stays until the step that replaces or deletes it, and what nothing used is deleted, `komrade-check-git` among it. | Moving code that later steps delete is wasted work. Tom decided. | [Step A4](plan.md#a4-workspaces-the-core) |
| The picker goes without merging from step A6 to step 26. | Tom: "I can live without merge for a while." | [Step A6](plan.md#a6-the-clients) |
| `komrade_hq` stays a binary of its own, released next to `komrade` for macOS, and `komrade hq` opens it. | It is for macOS alone and brings a graphics stack, and `komrade` runs on Linux and in every session. Tom agreed. | [The CLI](cli.md#the-daemon-and-its-clients) |
| Pairing moves to the feature `fleet` in step A6, over today's `komrade-net`. | Step A6 removes the API that `komrade machine` calls, and step F1 comes later. Tom agreed. | [Step A6](plan.md#a6-the-clients) |

### By Tom, on 2026-12-23

| Decision | Reason | Spec |
|---|---|---|
| The picker's `d` and `D` keep deleting a worktree that nobody adopted, and a whole clone once its name is typed. The control plane has an operation for each. | Tom decided. | [Removing a worktree](domains/workspaces.md#removing-a-worktree) |
| An adopted clone does not hold `komrade factory rm` back. When only clones are left, the factory goes, komrade forgets them as workspaces, and nothing on a disk is touched. | Tom decided. A clone cannot be archived or removed as a workspace, so its factory could never go. | [Removing a factory](domains/workspaces.md#removing-a-project) |
| In a worktree that I adopted, `komrade stop` removes the workspace: the session I am in and every other session of komrade's in it end, and the worktree goes, after a question when work would be lost. In one that I did not adopt it does what it does today. `komrade session rm` and the picker's `d` still end only the session in an adopted one. | Tom decided. | [The life of a workspace](domains/workspaces.md#the-life-of-a-workspace), [the CLI](cli.md) |
| Once `[projects]` goes, a worktree outside every factory may disappear from the clients. | Tom decided. | [Step A6](plan.md#a6-the-clients) |
| SQLite in this order: step A6, then a schema version and a backup before a migration for `archive.db`, then the sessions in SQLite with one import of their files, and all of it before step B1. Until then `archive.db` gets new tables or optional fields only. | Tom decided. | [The archive before phase B](plan.md#the-archive-before-phase-b) |

### By these specs, on 2026-12-23

| Decision | Reason | Spec |
|---|---|---|
| The health of the daemon, and what it polls, belong to the feature `fleet`, as a subject of its own. | The fleet says what each machine last said, and every daemon mounts it. As a subject it is served also when the directory cannot be read. A feature of its own would hold two fields. | [The health of the daemon](architecture/control-plane.md#the-health-of-the-daemon) |

### What these replace

| An older decision | Now |
|---|---|
| A factory is the one concept where there were projects and factories: "A factory replaces the project", and "there is no other grouping of repositories". | [A factory has projects](#by-tom-on-2026-12-27), and a project has the repositories. The `[projects.<name>]` of a machine's configuration is still something older, and goes. |
| A Komrade is not tied to one factory, and belongs to the fleet. | It belongs to one factory, and works on all of its projects. |
| The dialog that starts a workspace has the repositories to choose from, remembers them for each folder, and offers "Also in" for an issue. | It selects a project and no repository, and a repository joins later. |
| A workspace has an outer directory only when it takes several repositories. | Assumed: it always has one in a project of several repositories. |
| The session picker is not changed, and today's `komrade-api-*` does not move onto the control plane. | The picker is kept and rebuilt on the control plane, with everything it does. `komrade-api-*` and the overview leave once nothing reads them. |
| The agent software factory waits, and its crates stay in the repository. | Orchestration and Komrades are the factory, in phases D and E, and the seven old crates leave in [step D6](plan.md#d6-the-old-factory-leaves). |
| The mesh stays exactly as it is. | Its relay and its transport stay. Trust is proposed to become [one list](#one-trust-list). |
| The fleet model is a sketch, and the work now is the control plane with reviews. | The fleet is designed: [the fleet](domains/fleet.md). |
| One workspace context, `WorkspaceContext` in `komrade_workspace`, defines all stores, over `workspace.db`. | One archive context, `ArchiveContext` in `komrade_archive`, over `archive.db`. |
| Reviews live in the workspace of the daemon I review on, as these specs recommended for several factories. | Proposed: at [the hub of the factory](#where-reviews-live), as Tom first said. |
| The app has no terminal, and `T` switches my tmux client. | HQ shows sessions as tabs, and `T` goes to one. |
| The sidebar has places on top, and `Unread` and `All`. | The list has headings and cards alone, and `Workspaces` and `Inbox`. |
| The factory with the newest item comes first, and a folder stands where its newest item would. | Assumed: headings stay in one order, by name. |
| A strip above the tabs, a file tree beside the code, and a line of hints. | The card says what the strip said, the files are at the side of the window, and keys are in the palette and behind `?`. |
| The sessions feature stands next to today's API, and `workspaces` replaces it. | `sessions` is a [feature of its own](domains/sessions.md), next to `workspaces`: its crates grow, and do not leave. It owns sessions, their agents, their status and their terminals. |
| A review is handed to a session as text typed into its terminal. | It is mail, delivered through the agent's hooks. |
| Where the declared state lives, events across machines, the machine protocol: open. | A hub for each factory and a fleet directory on every machine. No event crosses machines: state, mail and the journal do. The protocol is [open in a new form](#the-control-plane-over-the-mesh). |

### By the epic

| Decision | Spec |
|---|---|
| Sessions and worktrees come from the daemon. | [Fleet](domains/fleet.md) |
| Pull requests reach the app through review, behind one contract that is a stream. GitHub's adapter fills it by asking, and no webhook of GitHub is used: see [by Tom](#by-tom). | [The feed](domains/changes.md#the-feed), filled by the adapter of each [forge](domains/changes.md#forges) |
| The daemon hosts the control plane and mounts review. | [The daemon hosts](architecture/README.md#the-host) |
| The sidebar works like the session picker, with every pull request that concerns me and their stacks. | [Inbox](domains/changes.md#inbox), [the inbox list](domains/hq.md#the-sidebar) |
| Shared `komrade_control_*` crates, and one `api`, `server` and `client` group per feature. | [Crate layout](architecture/crates.md) |
| Mockup version 2 with the command palette, and a native gpui diff. | [HQ](domains/hq.md) |

### By Tom

These were put to Tom while the specs were written, or came from him.

| Decision | Reason | Spec |
|---|---|---|
| Review computes the inbox, not the app. | The join is logic, so it belongs in a sans-IO crate, and one stream then brings rows that are complete. | [Review is downstream of the forges](townplan/README.md#review-is-downstream-of-the-forges-and-does-not-depend-on-them) |
| Every daemon mounts review, and review asks a forge only while someone follows its stream. | A daemon nobody follows costs nothing. | [The fleet](architecture/README.md#where-each-fact-lives) |
| The control plane is served on the daemon's Unix socket alone. | The TCP listener has no authentication. | [Over the network](architecture/control-plane.md#over-the-network) |
| The session picker is not changed. Pull requests stay in the session overview as they are, and the picker, the menu bar item's switch for polling GitHub and the cache of `komrade_github` keep working unchanged. | Tom: "do not change the session picker!!" Two lookups side by side are accepted. | [Worktrees, projects and the overview](architecture/fleet.md) |
| The agent software factory waits. Its crates stay in the repository, `komrade-agent`, `komrade-issue` and `komrade-workflow` among them, and nothing in this design builds on them. | Tom: "any agent software factory crate is not relevant yet, but everything around sessions in tmux is." | [The agent software factory](domains/orchestration.md#what-this-replaces) |
| `komrade-console` and `komrade-tmux-layout` are dropped. | The desktop app is the UI, and nothing applies a layout. | [Dropped](architecture/crates.md#leaves) |
| Today's `komrade-api-*` does not move onto the control plane. The sessions feature stands next to it. | The session picker reads through it, and the picker is not changed. | [Sessions, later](architecture/control-plane.md#the-features) |
| The inbox is generic: groups of rows, each with a name, a title and optional attachments, which a source states. It shows what the session picker shows, under projects: a session or a worktree, its pull request, and its stack under it. A pull request makes no row of a group. Things get into the inbox as a stream of sets that can be taken twice, and nothing is loaded ad hoc. Nothing new scans, and nothing reads the git state of a worktree. This replaces "the inbox is built from pull requests alone". Tom revised the last part on 2026-12-04, for commits alone: see the row on a branch with no pull request, below. He revised "a pull request makes no row of a group" on 2026-12-07: see the row on a change with no checkout, below. | Tom decided: "I just want to see for each session the pull requests/stacks/worktrees", "has to be idempotent", "for the love of god keep it flexible. The inbox screen should be able to be built without actual data, so the source maps it to inbox things", "it should be possible to add rows without this extra data". | [Inbox](domains/changes.md#inbox), [where review gets its data](architecture/sources.md#1-the-inbox-is-generic) |
| An agent is followed through a draft pull request, which it opens when it starts and pushes to as it goes. | Tom decided. It is a convention of the agent. | [Where review gets its data](architecture/sources.md#following-an-agent) |
| Inside komrade everything is a stream: a feed hands review what changed, and the control plane streams it to HQ. | Tom decided. | [The feed](domains/changes.md#the-feed), [the control plane](architecture/control-plane.md#live-stream) |
| No webhook of GitHub is used. GitHub's adapter asks, behind the same contract. | Tom decided. "Maybe later I will create a bot that listens to webhooks, but right now let's not." | [GitHub's feed](domains/changes.md#githubs-feed) |
| A Forgejo at home may push: its webhooks reach the daemon on the home network. | Tom decided. | [Forgejo's feed](domains/changes.md#forgejos-feed) |
| Work happens only while someone looks: the inbox while it is followed, and one pull request while its review screen is open. | Tom: "it doesn't need to happen all the time, only when I am reviewing". | [Work only while someone looks](architecture/sources.md#3-work-only-while-someone-looks) |
| A diff works without the internet: the head of a pull request is fetched into a clone on the machine, once. That clone is review's own: see the row on review's clones, below. | Tom decided. | [Review's own clone](domains/changes.md#reviews-own-clone) |
| Nothing polls, and nothing runs at an interval. `review.checkout_interval`, `review.local_change_interval` and `review.poll_interval` are gone. | Tom: "I don't want polling/intervals.. only streams". | [Where review gets its data](architecture/sources.md#where-a-clock-is-involved) |
| Review is generic over forges. One adapter for each kind of forge: GitHub's asks, and Forgejo's is told. A repository's forge follows from its remote. | Tom will run a Forgejo in his homelab next to GitHub. | [Forges](domains/changes.md#forges) |
| A forge is detected from the host of a repository's `origin` remote. `github.com` is GitHub and needs no configuration. Any other forge is named once, by host, with its kind and its token, in the global `~/.config/komrade/config.toml`, and never in a repository's `.komrade.toml`. A host that is neither has no forge, and its repositories work from git alone. | Tom: "just have it in my global config and detect from the remote. GitHub is from github.com, that does not even need to be configured, and Forgejo will be something on my home network / cruxy.eu domain." | [Forge](domains/fleet.md#forge) |
| GitHub is reached through `komrade_github` alone. | Tom: "github goes via komrade_github crate, not gh". | [Every forge sits behind its own adapter](townplan/README.md#every-outside-thing-sits-behind-its-own-adapter) |
| `komrade_github` keeps reaching GitHub through the `gh` CLI. What the adapter needs is added next to what the crate has. | Review cannot tell how the crate reaches GitHub, and the overview that the session picker reads goes through the same code, which is not to change. | [Existing crates](architecture/crates/shared.md) |
| komrade is the source of truth for reviews. Every review lives in komrade, on a change with or without a pull request, and none is posted to a forge. Agents now, and the factory later, act on komrade's reviews. | Tom: "I am doing reviews in our own komrade review thing and the agentic software factory will work based on my reviews in komrade, not the ones in GitHub." | [Reviews](domains/reviewing.md#reviews) |
| komrade works when a forge cannot be reached: what it last said is kept and shown as old, every head that was fetched has its diff, and marks and reviews are komrade's own. The Forgejo at home needs no internet. | Tom: "We should not depend on GitHub. GitHub can go down, so I want things to work offline on my own network/fleet." | [Change](domains/changes.md#change), [without the internet](architecture/README.md#without-the-internet) |
| Looking comes first: the inbox, the diff, the overview, the stacks and what is new since my last look are milestone 1. Review feedback is milestone 2. | Tom: "Review feedback is not high priority yet. I want the inbox + code diff/overview/changes/stacks first, so basically to see what the sessions have changed." | [Milestones](plan.md#phases) |
| Features are decoupled and react to each other through events. Each feature states its events, and the composition root wires the bus. | Tom: "event driven architecture: I want things to be decoupled and able to react to each other. The composition root wires up the event bus." | [Events](architecture/events.md) |
| The mesh stays exactly as it is. | Tom's relay already runs on his home network, so the fleet at home needs no internet today. The specs had proposed to move the relay and add local discovery. | [Without the internet](architecture/fleet.md#without-the-internet) |
| Reviews, and later issues, belong to the machine the factory runs on; for now that is the daemon the app talks to. With several factories this is [open again](#where-reviews-live). One workspace context defines all the stores, as in gaslightmq, and the first implementation is SQLite. No store is copied between daemons. | Tom: "factories/orchestrators will run on a certain machine, so reviews/issues belong there I think? Should we have a shared workspace context which defines all the stores, just like gaslightmq? For now it does not matter much yet; it can be stored in a sqlite for now." The specs had proposed that every daemon keeps the whole review store and syncs it. | [The workspace](domains/reviewing.md#the-archive) |
| There is one workspace context for all stores. When the factory comes back, its stores of issues and counters become stores of `WorkspaceContext`, and `komrade-store-sqlite` is folded into `komrade_workspace_sqlite`: one SQLite database and one crate. Until then review does not build on `komrade-store-sqlite`. | That crate stands on `komrade-issue`, `komrade-workflow`, `komrade-counter` and kibernetika, which stay out of review's path, and issues and reviews belong on the same machine. No step of the plan does it, since the factory is out of scope. | [The workspace context](architecture/crates/archive.md#the-archive-context) |
| Merging is an optional action of a forge, in step 26. | Approved as proposed. | [Forges](domains/changes.md#forges) |
| The fleet is declared: factories, with the machine each runs on, and sessions, with where they run, are declared once for the whole fleet and never in a file on a machine. A factory names its machine and its sessions run there; my own sessions can be placed on any machine. | Tom: "I do want to say: this factory runs on this machine, so its sessions go there. But my own sessions can get spread across machines. Sort of like Kubernetes." "I don't want the factory config to live on the daemon machine." | [The declared fleet, a sketch](domains/fleet.md) |
| tmux stays the runtime: every session is a tmux session in a real worktree that I can attach to. Containers, sandboxes and a Kubernetes cluster are no goals. | Tom: "I want to keep my tmux." | [The declared fleet, a sketch](domains/fleet.md) |
| The fleet model is recorded as a sketch and not designed in full; the work now is the control plane with reviews. | Tom: "okay, I guess we can stop here now and just focus on the control plane with the reviews." | [The declared fleet, a sketch](domains/fleet.md) |
| The two kibernetika crates are for the fleet's controllers, one loop for each daemon, and are no part of the factory's bucket. | Tom decided. | [Existing crates](architecture/crates/shared.md) |
| There can be several factories. Each has its own issues, workflows, orchestrator and agents, and runs on one machine; a change belongs to one factory at most. | Tom: "There can be multiple factories." | [Factories](domains/orchestration.md) |
| Events carry what makes sense for each, and the bus is in memory for now, behind a seam that a Redis or a Kafka can fill later. | Tom: "Just start simple for now, let the events carry what makes sense. It does not need to be perfect yet." | [The bus](architecture/events.md#the-bus) |
| HQ says which change it looks at by following the live stream of that change, and the content of the change arrives on that stream. No operation says that a review opened or closed. | LGTM on [the data-flow page](review-data-flow.html), 2026-12-04: choice A. A stream that ends cannot stay open by mistake, and content is never asked for. | [Subject streams](architecture/control-plane.md#subject-streams) |
| Selecting a row is looking at it. A change that gets its first follower has GitHub asked one round, unless one runs, and its head fetched when review's clone does not have it. | LGTM on [the data-flow page](review-data-flow.html), 2026-12-04: choice B. What I open is as GitHub has it at that moment, and a round that runs is not asked twice. | [The review screen](plan.md#what-is-built), [GitHub's feed](domains/changes.md#githubs-feed) |
| Review fetches ahead: the heads of a few unread changes, 10 until someone sets it, on a delivery, while the inbox is followed. | LGTM on [the data-flow page](review-data-flow.html), 2026-12-04: choice C. An unread change opens at once, also without the internet. | [Content](domains/reviewing.md#content) |
| A diff is read in a bare clone that review keeps itself, one for each repository, in komrade's data directory, and never in a clone I work in. | LGTM on [the data-flow page](review-data-flow.html), 2026-12-04: choice D. It works without the internet, for any repository, and writes into nothing of mine. | [Review's own clone](domains/changes.md#reviews-own-clone) |
| A branch with no pull request shows its diff: the commits that the clone on this machine has, fetched into review's own clone when I select its row and when I refresh, against the base that its row states. This revises "nothing reads the git state of a worktree" and "what is not pushed is not seen": review reads commits, in the git directory of a clone, when I look. It reads no working tree and writes nothing into a clone of mine. As settled then, such a change was never unread, and a pull request took over once there was one: Tom revised both on 2026-12-07, see the rows on the heads of a change and on the follow of a change, below. | LGTM on [the data-flow page](review-data-flow.html), 2026-12-04: choice E. It is the only way a repository that no forge knows shows a diff. | [A branch with no pull request](domains/changes.md#a-branch-with-no-pull-request), [what is built](plan.md#what-is-built) |
| GitHub is asked on events alone, with no timer: when HQ opens, when its window comes to the front, when a change gets its first follower and when I refresh. What it said goes stale in between, and the inbox says as of when. | LGTM on [the data-flow page](review-data-flow.html), 2026-12-04: choice F. It is "only while I look", and one that asks at an interval or is told fits behind the same contract later. | [GitHub's feed](domains/changes.md#githubs-feed) |
| `review.pull_request_limit` is set in `[review]` of the global configuration, which the daemon reads when it starts. HQ does not know it. | LGTM on [the data-flow page](review-data-flow.html), 2026-12-04: choice G. The daemon does the work, so the daemon holds the number. | [Configuration](architecture/README.md#configuration) |
| Following the inbox does not wake the daemon's overview. The inbox says as of when its rows are. Since [step A6](plan.md#a6-the-clients) the local heads and the order of the list do not hang on the overview: [the machine watches the branches](domains/changes.md#what-wakes-the-rows). | LGTM on [the data-flow page](review-data-flow.html), 2026-12-04: choice H. A session that tells the daemon that it started can wake the same stream later. | [The sources of the inbox](domains/changes.md#the-sources-of-the-inbox) |
| The pull requests that ask for my review are the ones that name me, and not the ones that name a team I am in. | LGTM on [the data-flow page](review-data-flow.html), 2026-12-04: choice I. A team request is for whoever takes it. | [GitHub's feed](domains/changes.md#githubs-feed) |
| The last delivery of each forge is kept in the workspace, and the next run of the daemon starts from it. The rows of a source are not kept: a source states them again. | LGTM on [the data-flow page](review-data-flow.html), 2026-12-04: choice J. With GitHub down, the inbox is what GitHub last said. | [The feed](domains/changes.md#the-feed), [step 16](plan.md#what-is-built) |
| Read and unread are kept by review, and new commits alone make a change unread. What others write on a forge and a check that turns red do not. | LGTM on [the data-flow page](review-data-flow.html), 2026-12-04: choice K. It works with no forge, and a forge's notifications say nothing of what I did myself. | [Read mark](domains/reviewing.md#read-mark) |
| Review knows changes, and no rows. A change is known while a checkout has its branch, or a forge has an open pull request of it. The inbox maps changes and checkouts to items, and a checkout is still mapped to an item by its source. Rows, groups and `RowId` are words of the inbox alone. This revises "a change is known while a row of the inbox names its branch". | Tom decided, 2026-12-07, on [the page on changes and items](changes-and-items.html): decision 1. Review is about changes, and the inbox is one way to show them. | [Change](domains/changes.md#change), [inbox](domains/changes.md#inbox) |
| The read mark is on the change, and decides read and unread. Unread is worked out, and never kept. | Tom decided, 2026-12-07: decision 2. Choice K of the data-flow page stands: review owns the mark. | [Read mark](domains/reviewing.md#read-mark) |
| A change has a local head, a pushed head, or both: the commit that a checkout on this machine has its branch at, and the head of its pull request. So a branch with no pull request can be unread. The source of checkouts states the head commit of each branch, read in the git directory of the clone. This revises "a change with no pull request is never unread" and "a change has one head". | Tom decided, 2026-12-07: decision 3. An agent that commits and pushes nothing is seen. | [Heads](domains/changes.md#heads) |
| Each item of the inbox has one read state, with a count of what is new when that is known, and knows nothing of heads. HQ says which head counts, here or pushed, as a parameter of its follow of the inbox, and the back end works the state out against it. | Tom decided, 2026-12-07: decision 4. One state for each item, and no pair. | [Read state](domains/changes.md#read-state), [the live state of the inbox](architecture/control-plane.md#the-live-state-of-the-inbox) |
| Read state belongs to what is behind an item, so a later kind of item brings its own. On the wire it is one field of the item, `state`, directly on it, with `new` beside it: no object wraps it, and it is no attachment. An attachment is a thing: a worktree, a session, a branch, a pull request, the place in a stack. | Tom, 2026-12-07: "unread is not a kind. Keep branch, pull request, worktree as kind, but put the seen and unseen state separately." Decision 5. | [The live state of the inbox](architecture/control-plane.md#the-live-state-of-the-inbox) |
| The events of the read mark are `ChangeRead` and `ChangeMarkedUnread`, and a head that moves on, the local one too, is `ChangeMoved`. No event names a row. | Tom decided, 2026-12-07: decision 6. Events are in the language of reviewing. | [The events of review](architecture/events.md#the-events-of-review) |
| Hiding what is stale is a time-based filter under HQ's Display options, "Changed in". It is a preference of the view, as local or pushed is, and no rule of review or of the inbox. | Tom, 2026-12-07: "I want to hide the ones that haven't changed recently", and "I guess I should have a time based filter under Display options." Decision 7. | [Display options](domains/hq.md#display-options) |
| The inbox is a sans-IO crate of its own, `komrade_review_inbox`, in review's group. Review's server owns both, and hands each event of review to the inbox before the bus gets it. | Approved on [the page on changes and items](changes-and-items.html), 2026-12-07, as recommended: choice A. The compiler keeps a row out of review, and HQ reads the same stream. An inbox that is a feature of its own can wait for a second domain with items. | [Inbox](domains/changes.md#inbox), [an event inside a feature](architecture/events.md#an-event-inside-a-feature) |
| A source states its rows once, and the statement is read twice: the inbox's crate reads the branches out of it, the server hands those to review, and then the rows to the inbox. | Approved, 2026-12-07, as recommended: choice B. One moment for both, so no item points at a change that review has not heard of. The feature `workspaces` replaces the source later. | [What the workspaces state](domains/changes.md#what-the-workspaces-state) |
| A change with no checkout is listed in the group that holds a checkout of its repository, and in a group named after its repository when there is none. One that is in the stack of an item is listed there, and nowhere else. This revises "a pull request makes no row of a group". | Approved, 2026-12-07, as recommended: choice C. I look for work by its project, and a pull request is work on that project whether I have a worktree of it or not. | [A change with no checkout](domains/changes.md#a-change-with-no-checkout) |
| Taking a mark back has its own event, in one pattern: `ChangeMarkedUnread`, `ChangeMarkedUnseen`, `FileMarkedUnviewed`. | Approved, 2026-12-07, as recommended: choice D. Undo sends each of those operations, and an event for one half of a pair is a trap. | [The events of review](architecture/events.md#the-events-of-review) |
| An event says that, and the inbox reads the rest through a view of review that only reads. So that nothing an item shows changes without an event, review also says `BaseChanged`, `ForgeStatusChanged` and `HeadFetched`, and the events that move an item carry when. | Approved, 2026-12-07, as recommended: choice E. | [An event inside a feature](architecture/events.md#an-event-inside-a-feature) |
| A finished review is one event, `ChangeReviewed`, with the verdict in it. This takes the place of `ChangeApproved`, `ChangesRequested` and `ChangeCommented`. | Approved, 2026-12-07, as recommended: choice F. A finished review is one fact, and the root can match on its verdict. | [Verdicts](architecture/events.md#verdicts) |
| `komrade_hq_change` keeps naming the row whose change it shows. | Approved, 2026-12-07, as recommended: choice G. It also shows an item that has no change, and it is the app's own state. | [The app as features](domains/hq.md#the-app-as-features) |
| The follow of a change carries the same choice of head as the follow of the inbox, so the screen shows the head that the dot counted. The option starts on what is pushed. This revises "a pull request takes over once there is one". | Approved, 2026-12-07, as recommended: choice H. The option is one thing, said the same way twice, and one mark is enough. | [The live state of a change](architecture/control-plane.md#the-live-state-of-a-change) |
| `ChangeMoved` says which head moved as a field: local or pushed, with its commit and when. | Approved, 2026-12-07, as recommended: choice I. A listener that does not care matches once, and a third kind of head is a value. | [The events of review](architecture/events.md#the-events-of-review) |
| HQ follows the inbox as a subject of review, named by the head that counts: `unread=pushed` or `unread=local`. No operation sets the choice, and the control plane gains nothing. | Approved, 2026-12-07, as recommended: choice J. Review works only for a choice that someone follows, and two windows can differ. | [The live state of the inbox](architecture/control-plane.md#the-live-state-of-the-inbox) |
| The last activity of an item is one moment on the item, `changed_at`, which the inbox writes: the newest of the moments that count, of the item and everything under it. | Approved, 2026-12-07, as recommended: choice K. One item, one read state, one moment: the back end works out, and HQ shows. | [The last activity of an item](domains/changes.md#the-last-activity-of-an-item) |
| The list is ordered by last activity, the newest first: in a group, and the groups by their newest item. This takes the place of "groups come in the order I worked". | Tom, 2026-12-07: "The ones I am working on right now should be more on the top." Approved as recommended: choice L. | [The inbox list](domains/hq.md#the-inbox-list) |
| Commits here, pushes and what a forge says of a pull request, what happens in a session and my reviews count as activity. My reading does not. | Approved, 2026-12-07, as recommended: choice M. The list would move under me while I go through it. | [The last activity of an item](domains/changes.md#the-last-activity-of-an-item) |
| The time filter narrows `Unread` as it narrows `All`: an unread item is left out like any other. | Approved, 2026-12-07, as recommended: choice N. The stale items would otherwise stay where I see them first. | [Display options](domains/hq.md#display-options) |
| The button of Display options is lit while it leaves something out, and one last line of the list says how many items are not shown, why, and how many of them are unread. Enter on it widens the window one step. A search looks past the time filter. | Approved, 2026-12-07, as recommended: choice O. | [Display options](domains/hq.md#display-options) |
| "Changed in" stays in HQ, and is no parameter of the follow: the back end sends every item with its `changed_at`. It starts on the last week. | Approved, 2026-12-07, as recommended: choice P. A window needs only a clock, and the back end has none. | [Display options](domains/hq.md#display-options) |

### By these specs

Each of these is a call that was left to the design.
The spec gives the reason.

| Decision | Spec |
|---|---|
| A worktree and a pull request are joined by repository and branch, never by a path. | [Repository](domains/workspaces.md#repository) |
| A change is a branch of a repository, known from a checkout or from its pull request. | [Change](domains/changes.md#change) |
| A stack is built from the bases of pull requests. | [Stack](domains/changes.md#stack) |
| A delivery of a feed is every pull request that concerns me on one forge, and review names no repository to a forge. | [The feed](domains/changes.md#the-feed) |
| The inbox groups by repository, under the name of the project. | [Groups](domains/changes.md#groups) |
| Marks are review's own, and are kept under the change: a repository and a branch, and never a row, a worktree or a pull request. The seen mark names the commits I saw, which review's clone keeps, so "new since my last look" needs no forge, and no diff is kept for a mark. | [Marks](domains/reviewing.md#marks) |
| The review screen is about the change that the selected row names. A row that names no branch shows itself, and nothing is followed, fetched or marked for it. | [The review screen](plan.md#what-is-built) |
| A thread is placed on a new diff by the text of its lines, and is outdated when they are gone. | [Where a thread sits](domains/reviewing.md#where-a-thread-sits) |
| Review hears nothing of sessions. The feature `workspaces` states its workspaces and sessions as an event, and the host routes it to review as stated branches and to the inbox as items. | [Events](architecture/events.md) |
| A change of the live stream is one repository's whole part of the inbox. | [The live state of review](architecture/control-plane.md#the-live-state-of-review) |
| The control plane stays on one machine, and daemons use the mesh. | [The control plane stays on one machine](townplan/README.md#the-control-plane-carries-and-knows-nothing) |
| Wire types are the `api` crate's own. | [Principles](architecture/crates.md#principles) |
| What the app decides is sans-IO: each feature of it is a crate that is sans-IO without its view, such as `komrade_hq_inbox`. | [The app is features and a root](architecture/crates/hq.md#the-app-is-features-and-a-root) |
| `docs/architecture.md` is folded into these specs and deleted. | [What became of it](architecture/README.md#what-this-design-replaces) |
| The mockups stay at `docs/specs/pr-review-v1.html` and `docs/specs/pr-review-v2.html`, where the epic links to them. | [Related material](README.md#related-material) |
