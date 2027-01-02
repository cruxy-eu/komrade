# HQ

HQ is the desktop app: where I oversee the fleet, work in its sessions and look at what they changed.
Its crates are `komrade_hq`, its features `komrade_hq_inbox`, `komrade_hq_terminal`, `komrade_hq_change`, `komrade_hq_start`, `komrade_hq_mail`, `komrade_hq_questions`, `komrade_hq_board`, `komrade_hq_komrades`, `komrade_hq_journal` and `komrade_hq_fleet`, and what those share: `komrade_hq_shell`, `komrade_hq_theme`, `komrade_hq_code` and `komrade_hq_prose`.
It is where I work in my sessions, with no terminal window of their own, and how I look at review.
It is a native window, dark and quiet, and every part of it answers to a key.

The design is the main screen, [`hq-main-screen.html`](../hq-main-screen.html), which Tom approved on 2026-12-27: open it in a browser and click.
The screens on which I answer what waits for me have a page of their own, [`hotline-and-briefing.html`](../hotline-and-briefing.html).
Older mockups stay the reference for what it does not draw: [`pr-review-v2.html`](../pr-review-v2.html) for reviewing inside [Changes](#changes), and [`hq-v3.html`](../hq-v3.html) for what the [places](#places) hold.
Where one of them differs from the main screen, the main screen holds, but for the word [`Hotline`](#reaching-them) above the list.

The app holds no state of review, or of any other feature.
It holds what I look at, and this document describes that: the concepts of the app as state, before anything is drawn.

A line that starts with *Assumed* is not decided by Tom.
komrade is built on it until he says otherwise, and the open questions list them all, of [the main screen](../open-questions.md#what-is-assumed-of-the-main-screen), of [Questions and the Briefing](../open-questions.md#what-is-assumed-of-the-hotline-and-the-briefing) and of [projects](../open-questions.md#what-is-assumed-of-projects).
[The plan](../plan.md#the-main-screen) says which part is built when.

## The window

```text
┌ list ─────────────────────────────┬ main area ──────────────────────────────┬ files ───────────┐
│ All factories ⌄                 • │ ✳ claude ×   ✳ fixes   >_ shell   +   … │ Files  Changed 4 │
│ ⌕ Search                          ├─────────────────────────────────────────┤ ▸ docs           │
│ Workspaces  Inbox 5  Hotline 2  + │ > Give every change of the stream a     │ ▾ gadgets_api    │
│ G gadgets ⌄                     + │   revision …                            │   ▾ src          │
│ ╭───────────────────────────────╮ │                                         │       errors.rs M│
│ │ ◐ live-stream         ● 2 new │ │ • Changed gadgets_api/src/revision.rs   │       lib.rs     │
│ │ ⑂ #104 feat(api): …         ✓ │ │                                         │   Cargo.toml     │
│ │ >_ claude  works           2m │ │                                         │                  │
│ ╰───────────────────────────────╯ │ >                                       │                  │
│ platform/0.19 ⌄                 + │                                         │                  │
└───────────────────────────────────┴─────────────────────────────────────────┴──────────────────┘
```

| Part | Shows |
|---|---|
| **List** | Every workspace as a [card](#cards), under the [heading](#headings) of its project and folder, with the [switch of factories](#the-switch-of-factories) on top. See [the sidebar](#the-sidebar). |
| **Main area** | The open workspace, as [tabs](#the-tabs-of-a-workspace): its sessions, and its changes. Tabs can stand in [panes](#terminal-panes) next to each other. |
| **Files** | The [files](#the-files-at-the-side) of the open workspace. |

- **There is no strip, no title bar with text and no line of hints.**
  The card says what a workspace holds, and the number, the title and the checks of a pull request are at the top of [Changes](#changes), with who opened it when I did not and the branch it merges into when that is no default branch.
  Why a pull request concerns me is said nowhere.
- **No bar runs across the window**: the list, the main area and the files each start at its top, with a head of their own.
  The head of the list has the lights of the window, the switch of factories and the button that hides the list.
  While the list is hidden, the lights and the button that shows it are at the left of the main area.
  The window moves by any of these heads, where they have no button, and a double click on one does what the system says.
- **Keys are named in the palette, in menus, in tooltips and behind `?`**, and nowhere else on the screen.
- **The list and the files hide**, each with a key and a button, and the main area takes their room.
- **In a narrow window the sides give way before the main area does**: first the files and then the list, down to a width in which a name can still be read.
- **The list is as wide as I drag it.**
  Text in it is cut off when it is narrow, and never wrapped.

## The sidebar

The sidebar is the list of the workspaces, and the only navigation there is.
It is drawn from the live state that review calls [the inbox](changes.md#inbox).
What I call `Inbox` on the screen is a [filter](#the-inbox-is-a-filter) on it, and no screen of its own.

### The switch of factories

At the top of the sidebar I choose which [factory](workspaces.md#factory) the list is about.

- **"All factories" is the first line and the default**, and then comes each factory by its name, with how many things of it need me.
- **The list, `Inbox` with its number, and the search follow it.**
  With one factory chosen, only its projects are there.
- **A dot on it says that something in another factory needs me.**
  Under "All factories" there is none: everything is in the list.
  What needs me is what [`Inbox`](#the-inbox-is-a-filter) keeps, so a session that is blocked, waits for me, or failed and I did not look since puts it there, and one that is done does not.
- **The [palette](#command-palette) searches everything all the same**, and has "Factory: <name>" for each and "Factory: all".
- **Opening something of another factory switches there**, so what I opened is in the list.
- **A heading names no factory**: it stays the project and the folder in one path.
- *Assumed*: **what is of no factory is there under "All factories" alone**: the free sessions, and the pull requests of a repository of no project.
- *Assumed*: **the app starts on "All factories"**, and does not keep what I chose when it quits.
- *Assumed*: **with one factory there is no switch.**
- *Assumed*: **the numbers say what needs me whatever I search for**, and follow Display options as the number of `Inbox` does.
- *Assumed*: **a factory with no project says "No workspace is here."** in the place of the list, and one whose projects are empty shows their headings.
- *Assumed*: **work that I start at no place starts in the first project of the chosen factory.**
- **It hides with the sidebar.**
  The palette still switches then.
- **A click elsewhere or `esc` closes its list**, and does nothing else.

The app joins the two itself: the inbox says the project of each group, and the live state of [`fleet`](fleet.md) says the factory of each project.
Neither review nor the inbox knows a factory.
It was built in [step P6](../plan.md#p6-the-switch-of-factories).

### Headings

A heading is a project, or a [folder](workspaces.md#folders) of one, as one path: `platform`, `platform/0.19`, `platform/0.20/fixes`.

- **The project and the folder are one line**, and not two levels of a tree.
  The last part is the bold one, and the first heading of a project has its initial in front.
- **A path that is too long is cut in its middle**, so the project and the last folder stay readable.
  When that is not enough the project is cut, and the last folder only when nothing else is left to cut.
- **The heading of a project's root comes first, and its folders after it**, by their names, numbers as numbers: `0.9` before `0.10`.
- **Nothing is drawn between two projects, and no line runs from a heading to its cards.**
- **Every heading has a "+" at its right end**, always there and quiet, also when it is collapsed and when its path is cut.
  It opens [the dialog that starts a workspace](#starting-a-workspace-and-a-session) with that project and that folder filled in, and its tooltip says so: "New workspace in platform/0.19".
- **A project with no workspace has its heading too**, so that I can start one there.
  It is left out under `Inbox` and while I search.
- **A heading can be selected**, so that `N` makes a workspace there.
  It is marked as the selected card is, but quieter, and the main area keeps showing the workspace that is open.
- **It collapses and expands**: with a click on its arrow, with `⏎` or space, and with `←` and `→`.
  A click on its name selects it.
  Collapsed, it says how many workspaces it holds, with a dot when one of them needs me.
  What I collapsed is not kept when the app quits, and a search looks into it.
- **A folder has no read state of its own.**

### Cards

Each workspace is a card, always drawn as one, with a border.

```text
╭ ◐ live-stream                       ● 2 new ╮    its status, its name, and what is new
│ ⑂ #104  feat(api): operations, errors…    ✓ │    a line for each pull request, with its checks
│ >_ claude  A revision for every…  works  2m │    a line for each session: what it is about, its status and its age
│ >_ shell                                 1h │
╰─────────────────────────────────────────────╯
```

- **The card is what I select, and selecting it opens the workspace** in the main area, with the tabs as I left them.
- **A pull request has a line of its own**: its number, its title and its checks.
  It is called by the code of its repository, `w#13`, and `#13` when its project gives that none.
  A workspace whose branch has none shows the branch, when that is not called as the workspace is.
- *Assumed*: **a repository of the workspace that changed nothing yet has a line too**, next to the pull request of another: "widgets, no changes yet".
  A workspace with no pull request shows its branch alone, however many repositories it has.
  Nothing says yet whether a branch has commits of its own, so the line can be wrong: it is there until a pull request was opened, also when something was committed.
  So I see on the card that [a repository joined](workspaces.md#adding-a-repository).
- **Checks are a sign at the end of that line**: a green check, a red cross, a yellow dashed ring that turns while they run, and a dash when there are none.
  There is no sign when the forge did not say them.
  Today the ring stands still.
- **In a card with several pull requests, a line is a shortcut**: it selects the same card, at that repository.
  Only the repository that I open is marked read.
- **A session is a line**: its name, its title, its [status](sessions.md#status) in a word, in the colour of its sign, and its age, which is the time since its agent came to that status.
  In a narrow list its title goes first, and then the word for its status is cut: a short name such as `claude` is always whole, and so is the age.
  An agent that is idle has no word here, only its age: the word `idle` is for the [CLI](sessions.md#status).
- **A session with no agent is a plain shell, and has no status**: its line has the time since it started, and no word while it runs.
  *Assumed*: one that does not run says `stopped`.
- *Assumed*: **a session whose directory is gone or out of reach says that**, whatever its agent does.
- **The lines of the sessions come from the [stream of the sessions](#connection)**, joined to the card by the ID of each.
  While nobody says them, because the daemon does not serve them or the stream ended, the cards stand without them, and a line below the list says why, unless the notice of a daemon that does not answer says it already.
  *Assumed*: what the agents did still counts for the order, for `Inbox` and for the dots during ten seconds after the stream ended, so no card moves when the daemon starts again.
  After that, and at once when the daemon does not serve them, it counts for nothing.
- **A card under another is one step to the right, on a line that comes down from the first**, and says how it came there: `on fail-fetch` when its branch is stacked on the one of the other, and `from fail-fetch` when it was started from a session of it.
  A card deeper in the tree is not further to the right: its words name the one it belongs to.
  A child workspace from another folder than its parent is under its parent.
- **A pull request with no workspace is a card too**, under `Workspaces` and `Inbox` alike, and says "no workspace".
- **A worktree that nobody adopted is a card only when something goes on in it**: a session of komrade, or a pull request that the inbox lists.
  It says "not adopted" in grey.
  The others are [behind one line](#worktrees-that-are-not-adopted).
- **A draft pull request is marked as a draft**, and is a line like any other.
- **A workspace whose machine does not answer is greyed**, with since when, and shows what it last was.
- **Text is cut off, and never wrapped.**

| [Status](sessions.md#status) | On the card |
|---|---|
| Working | An orange ring that turns. |
| Blocked | A red dot. |
| Waiting | A blue dot in a blue ring. |
| Error | A red dot, as for blocked: the word `failed` on the line of its session tells them apart, and the tooltip of the dot. |
| Done | A green check. |
| Idle, or none | The sign of a branch. |

The sign of a workspace is that of the session that needs me most: blocked before waiting, then failed, then done, then working.
It is the sign of its own sessions, and a card under it has its own.
A ring turns without drawing a view again: the window moves it in what it drew before, and shows that again 15 times a second at most, however many turn.
It stops when no ring is in sight, and when the window is covered, minimised or hidden.
It stands still when macOS is set to reduce motion, which the app reads when it starts and each time that I come to its window or leave it.
A turn that failed asks for me until I [looked at its session](../architecture/agents.md#status), which the daemon says.
The card that I am on keeps its place in the list when I looked at what failed or is done in it, until I leave it.

### The inbox is a filter

`Workspaces` and `Inbox` above the list are two views of the same list, and `G` `I` goes from one to the other.
In a list that is too narrow for every word, `Workspaces` is left out.
`Hotline` next to them is no view of it: it leads to [the screens on which I answer](#the-hotline-and-the-briefing).

- **`Inbox` keeps what needs me**, and its number counts it.
  What that is grows with what komrade knows:

  | From | It keeps a card with |
  |---|---|
  | [H1](../plan.md#h1-the-list) | An unread change, or a check that failed. Also a pull request that has no workspace here, by itself or under a workspace. |
  | [B1](../plan.md#b1-hooks-and-status) | A session that is blocked or waits for me, or whose turn failed and I did not look since. |
  | [D4](../plan.md#d4-the-board-in-hq) | A [gate](orchestration.md#gate) that waits for me. |

- **Mail is on no card**: what I did not read is in the [Walkie Talkie](#the-safehouses-in-a-list).
- **It keeps the headings, the cards and their keys.**
  A heading with nothing in it is left out, and so is the line of the worktrees that are not adopted.
- **The card I am on stays while it is selected**, also when nothing in it needs me any more.
- **It says so when nothing needs me**: "Nothing needs you, Komrade."
  The card I am on stays below that sentence.
- **It takes the place of `Unread` and `All`.**

### Worktrees that are not adopted

A project may have a hundred worktrees that nobody [adopted](workspaces.md#made-by-komrade-or-adopted) and in which nothing goes on.
They are behind one line at the end of the project, "96 not adopted", whatever folders they are in, and no card and no button is drawn for each.

- **A click on the line, or `U`, opens the [palette](#command-palette) with them alone**, each with its folder, its name and its branch.
  `U` opens the ones of the project I am in, and otherwise the first.
- **When the worktree I am at goes, I am at none until I move or type**, so `⏎` never adopts another one than I saw.
- **Typing keeps the worktrees that have every word, in any order.**
  `↑` and `↓` move, `⏎` chooses, and `esc` or a click beside it closes it and gives the keys back to where they were.
- **It has a largest height and scrolls**, and draws only what is in sight.
- **Nothing is marked read or selected by opening it or moving through it.**
- **Choosing a worktree adopts it**, under the name that komrade proposes, as `komrade workspace adopt` does without `--name`.
  The line says so while it runs, "96 not adopted · adopting 0.19/fix_retry…".
- **Once it is adopted, the card of the workspace is there and selected**, unless I selected another one, or typed in a session, in the search, in a note or in another text field, meanwhile.
  The inbox's own stream brings it, under the same row, so the app follows no workspaces for it.
  Adopting is not reading.
- **A refusal is said in a [toast](#toasts), in the words of the daemon**, and the worktree stays in the list.
  It goes when I choose that worktree again, or when it was adopted after all, and stays when the worktree only left its project.
  When its name is taken, the toast has a button that copies `komrade workspace adopt <path> --name `, for the name I write after it.
  When no daemon answers, or an older one that cannot adopt, it says that.
  When the answer was lost, it is not known whether the worktree was adopted, and the toast says so until the list shows that it was, or has the worktree no more.
  An adoption whose sessions were not kept yet did happen, and its toast is a warning.
- **The line counts all of them, whatever their age.**
  "Only with a pull request" leaves the line out.
- **A search of the list looks behind the line**: the line counts the ones it finds, and opens with the same words.
- **`J` and `K` pass over it.**
- **The card I am on stays while I am on it**, also when its session ends, and goes behind the line when I leave it.
- **Without a project nothing is behind a line.**

### Toasts

What goes wrong with something I did is said in a toast: a small card at the bottom right of the window, over everything, the palette too.
It takes no room, so nothing moves when it comes or goes, and it takes no keys.
While a question or [the dialog that starts work](#starting-a-workspace-and-a-session) is open the toasts are at the top right, as the answers and the button are at the bottom of those.

- **It says what happened in its title, and why below it**, wrapped at the width of the card, and may have one button.
  That copies a text, and the toast stays, or it goes to what the toast is about, which ends it.
- **A failure stays until I dismiss it**, with its cross or with `esc`, which closes the palette or the list of every key first, and then does what comes before a toast in [the table of keys](#the-keys).
- **A warning goes by itself after ten seconds**, but not while the mouse is on it, and the ten seconds start again when the mouse leaves.
- **Three are in sight at most, the newest at the bottom.**
  An older failure waits, and comes back when there is room.
- **A toast about the same thing takes the place of the old one.**
- **What went well needs none**: I see it happen.
  The end of a workspace whose question I closed has one, which goes by itself as a warning does.

The shell holds the toasts, and any feature can say one, as an event.

### The inbox list

The app arranges what review's inbox hands it: it orders the items, and leaves out the ones a filter does not keep.
An item is a row of a group, a workspace of a project, with everything under it, and it is judged whole.

- *Assumed*: **headings do not move by themselves.**
  Projects come first, and then the repositories of no project, each by their name.
  The headings of a project come as [above](#headings), so the "+" of a folder is always where it was.
  This takes the place of "the project with the newest item is first" and "a folder stands where its newest item would".
- **Under a heading, what needs me comes first**, then what is done and unread, then what works, then the rest.
  That is the order of the [roll-up](sessions.md#status), over the sessions of the item and of everything under it.
  An unread change or a check that failed gives an item no other place.
  Today the app works it out, from [the stream of the sessions](#connection): the back end's inbox names a session and not its status.
- **Among the same, the newest comes first.**
  The item that moved last is on top: the one with the newest [`changed_at`](changes.md#the-last-activity-of-an-item).
  Two that moved at the same moment are listed by their title, and an item with no moment comes last.
- **Under an item nothing is ordered by time.**
  A stack is in the order of its branches, as the inbox hands it over.
- **The list moves when a message arrives, and never under a key.**
  The selection stays on its item, also when that goes to another heading, as when I declare its project.
- **What I look at stays where it is when cards above it come, go or move.**
  The first card in sight that did not move up itself keeps its place in the window.
  At the top of the list nothing is held, so new work shows there at once.
- **Folding a heading does not move it**: the list scrolls only to what a key or a click selected, or when a search or a filter made it another one.
- **My reading moves nothing.**
  Opening an item is no activity, so the list does not move while I go through it.
  *Assumed*: an item that is done keeps its place when I look at it, for as long as it is selected, and goes to its new one with the first message after that.
- **A dot marks an unread item**, with the number of `new` beside it when the item has one.
  An item is unread when its [`state`](changes.md#read-state) is `unread`.
  The app knows nothing of heads: it shows what the item says.
- **`/` searches by words in any order**, over the address of the workspace, its folders among it, its branches, the number, the title and the author of its pull requests, the names and the titles of its sessions, and the names and the aliases of the project and of its factory.
  A heading stays visible while one of its cards matches.
  It is the rule of the session picker.
  A search looks past the time filter of [Display options](#display-options), and marks what it found outside the window: I search for one thing by its name.
- *Assumed*: **the list says how current its sources are only when one is not**: one quiet line at its end, `GitHub · as of 14:02`, or why it cannot be asked.
  An empty list says why it is empty.
  See [the sources of the inbox](changes.md#the-sources-of-the-inbox).
  The line stays in sight while the list scrolls.
- *Assumed*: **on a first start the list says what comes next.**
  Without a project it says "No project yet", and that `N` has the commands that declare one: in the place of the list, or over the pull requests of repositories when there are some, and in the Inbox too.
  It says so only once the daemon knows it.
  Until the daemon looked everywhere it says "Still looking for projects.", and when the daemon does not answer, its sources say why.
  With projects of which none has a workspace, and worktrees in them that are not adopted, it says over the headings that `U` lists those, and that `N` starts a workspace.
  Nothing is adopted for me.
- **Free sessions are listed apart, under the projects**, each by its name, with its agent and its status when it has one, next to the tmux sessions that komrade did not start.
  A free session belongs to no workspace: see [the free session](sessions.md#the-free-session).
  The lobby is not listed.
  Today a line below the list counts and names every session of komrade that is on no card, without its status, one whose row is not there yet among them, so no card moves when one starts.
  So a free session that is blocked has no sign, and is not in `Inbox`: that is [open](../open-questions.md#where-a-free-session-that-needs-me-shows).

## Display options

Display options is one page of what the list and the code show.
*Assumed*: it opens in the [palette](#command-palette), because the main screen has no button for it.

Each line is a [setting](#settings) of the app, kept in `hq.toml`, so it is the same the next time I open the app.

| Line | Values | Starts on | Means |
|---|---|---|---|
| Changed in | The last day, the last week, the last month, any time | Any time | An item is listed when its `changed_at` is that recent: 24 hours, 7 days or 30 days back from now. "Any time" leaves nothing out. |
| Unread counts | What is pushed, what is here | What is pushed | Which [head](changes.md#heads) the read state of each item is worked out against. |
| Show | Everything, only with a pull request | Everything | Whether an item with no pull request is listed. |
| Files at the side | Shown, hidden | Shown | Whether the [files](#the-files-at-the-side) are drawn; `⌥F` too. |
| Files | One at a time, all one after the other | One at a time | Whether the code shows [every file](#every-file); `⌥A` too. |
| Overview | Slides over the code, replaces the code | Slides over the code | Where [the overview](#the-overview) opens. |
| Code size | 70% to 200%, in nine steps | 100% | How large the code is drawn. After the largest size comes the smallest; `⌘+`, `⌘−` and `⌘0` too. |

The first three lines are what the inbox offers, and the last four what the change offers: the app joins them, so neither feature names the other.

- **"Changed in" stays in the app.**
  The back end sends every item with its moment, and the app leaves out what is older than the window.
  A window needs only a clock, and the back end has none: an item gets old with no event.
  The app is handed the time with every key and every message, and judges the age then, so an item drops out a little late, and nothing ticks.
- **"Unread counts" travels to the back end.**
  The app follows [the inbox](../architecture/control-plane.md#the-live-state-of-the-inbox) for the head of this option, and the back end answers with one state for each item, worked out against that head.
  When I change the option, the app lets go of the inbox it follows and follows the one for the other choice, which starts with a snapshot.
  The stream of the change I look at is followed with the same choice, so the diff is of the head that the dot counted.
- **Why it starts on what is pushed**: a checkout of mine that is behind its pull request would otherwise hide what was pushed, and a branch with no pull request uses its local head either way.
- **Why it starts on any time**: every workspace is in the list until I say otherwise.

What the time filter leaves out, and how the list says so:

| Rule | The app does |
|---|---|
| What is left out | An item whose last activity is older than "Changed in" says, and an item with no moment. |
| A stack | Listed whole or left out whole, by the newest moment of anything in it. |
| A heading with nothing left | Not listed, as with every filter. A project that has no workspace at all keeps its heading under `Workspaces`. |
| Unread | The time filter narrows `Inbox` as it narrows `Workspaces`: an unread item is left out like any other. |
| An item with a session that is blocked, waits for me, or failed and I did not look since | Never left out, and "Show" does not leave it out either. |
| The item I am on | Never left out while it is selected. |
| A search | Looks past the time filter, and marks what it found outside the window. |
| How I see that items are left out | The last line of the list says how many are not shown, why, and how many of them are unread: `17 not shown: no change in the last week · 4 unread`. |
| The last line | I can select it, and Enter on it widens the window one step: from the last day to the last week, to the last month, to any time. |

One filter means one thing.
An item is unread because it moved, and a move is activity, so an unread item is in the window until I leave it for as long as the window is.
The last line says that it is still there.

## Machines in the sidebar

The sidebar has one view setting for machines, and the session picker has the same.

| Setting | The sidebar shows |
|---|---|
| **Hidden**, the default | Project, folder, workspace, sessions. No machine is named on a workspace or on a project. |
| **Grouped by machine** | A group for each machine and under it the projects and the workspaces that run there. |

- **A machine appears where it is the subject**: the Fleet [place](#places), "Runs on" of [a new workspace](#starting-a-workspace-and-a-session), and the journal.
- **A workspace whose machine does not answer is greyed either way**, with since when.

## The tabs of a workspace

The main area is the open workspace, as tabs.

| Tab | Shows |
|---|---|
| **A session** | Its [terminal](#terminal-panes). One tab for each session, called by the name of the session, with the [sign of its agent](#the-sign-of-an-agent). |
| **Changes** | [What the workspace changed](#changes). |
| **Walkie Talkie**, with [step B4](../plan.md#b4-the-walkie-talkie-in-hq) | The [safehouses](walkie-talkie.md) that its sessions take part in. |
| **Tasks**, with [step D4](../plan.md#d4-the-board-in-hq) | The [tasks](orchestration.md) whose dispatches run in it, or in its child workspaces. |

- **Changes is a tab like the others**, opened when I want it, also next to a session.
  A command does it, or a file or a pull request that I choose.
- **The "+" after the tabs, or `⌘T`, opens a menu** that I search by typing, in this order: the sessions that run without a tab, a new session with an agent or with a plain shell, Changes, and "Add <repo>" for each repository of the project that the workspace does not have.
- **"Add widgets" [adds that repository](workspaces.md#adding-a-repository) to the workspace**, on the branch of the workspace.
  The card then has a line for it, and the files at the side a folder.
  While it is made the line says so, and when it cannot be made a [toast](#toasts) says why, in the words of the daemon.
  When the answer was lost, the toast says that it is not known, until the repository is there.
  It is a command of the palette too.
- *Assumed*: **it is not offered where it would be [refused](workspaces.md#adding-a-repository)**: for a pull request with no workspace, and for a workspace whose directory is a worktree itself, that is archived, or whose worktrees are not all made.
  The daemon says [which can join](../architecture/control-plane.md#the-live-state-of-workspaces).
- **Closing a tab ends the thing.**
  `×` and `⌘W` on the tab of a session that komrade started end that session, and it goes from its card at once.
  With only a prompt in it there is no question.
  When an agent or another command runs in it, [the question](#ending-a-session) comes first: `⏎` ends it, and `esc` leaves it all as it was.
  *Assumed*: a command that is stopped or in the background counts too, and the question also comes when the daemon does not say what runs.
  It comes too when that answer took longer than a second, because something may have started since.
  Once I typed anything since, or went to another tab or workspace, nothing ends and no question comes: the tab stays.
- **A session that komrade did not start is never ended so.**
  Its tab closes, tmux goes on, and a click on it in its card opens it again, as does the menu of the "+".
  What decides is what the daemon says of the session, and never its name: when it does not list the session as one of its own, nothing is ended.
- **The tab Changes only closes**, and quitting HQ or closing its window ends nothing.
- **A session has a menu**, behind the `…` at the right of the tabs, or with a right click on its tab or on its line in the card: open it in my terminal, move its tab, and end it.
  One that komrade did not start has "Close the tab" there too.
  *Assumed*: a right click in the card goes to the session first.
- **A workspace with no tab says so**, and offers Claude, a plain shell, and Changes when it has any.
  Opening a workspace starts nothing by itself.
- *Assumed*: **a session that I start here comes to the front with the keys**, as soon as the list has it in its workspace.
  When I went to another tab, to the list or to a text field meanwhile, it only gets its tab.
  The same when I typed in a session or in a text field meanwhile: the rest of my line, and its `⏎`, would answer what Claude asks when it starts.
  Of two that I start, the last one comes to the front.
  A workspace starts one at a time: until the daemon answers, none is offered there again.
- **What the daemon refuses is said in a [toast](#toasts)**: a session that does not start, a session that does not end, and one that does not open in my terminal.
  When the daemon gave no answer, the toast says that it is not known, and there is none when the list already shows how it went.
  A session that is there does not show whether Claude started in it, so then the toast stays.
- **The second click of a double click does nothing in a menu, in the dialog and on the buttons of a workspace with no tab**, because something else may be under the mouse by then.
  A line of [Display options](#display-options) stays where it is, so there every click counts.
- **The menu of a session moves its tab to the right**, also into a new pane.
  *Assumed*: it names another way only when a pane is there, so that the menu stays short.
- **An agent that I start here starts with its own default model, and waits for my prompt.**
  When it does not start, its session is there as a plain shell and comes to the front all the same, and a toast says why, and how I start the agent there by hand.
- **The tabs and the panes of a workspace are [kept by the daemon](workspaces.md#its-tabs-and-panes)**, so every HQ shows the same, and a change in one shows at once in the others.
  HQ shows what I do at once, and asks the daemon for it.
  When the daemon refuses, its layout is back, and a [toast](#toasts) says why.
  A refusal because the session ended says nothing: its tab is gone anyway.
  After HQ lost the daemon, what the daemon has counts.
- **Until the daemon said how the tabs are laid out, none is drawn.**
  *Assumed*: after 0.3 seconds the main area says "Loading the tabs…", and until then it is empty.
  A daemon that keeps no layouts is no reason to wait: HQ then lays the tabs out itself, and nothing is kept.
  The same holds for a pull request with no workspace and for a free session, which no daemon keeps a layout of.
  A session or Changes that I go to in that moment, or a session that I started, comes to the front once the tabs are there.
- **A worktree that is adopted while I am in it keeps the tab in front, and the keys stay there.**
  From then on the daemon keeps its layout.
  The panes that I made in it before and the tabs that I closed are not kept: each session has a tab again, in one pane.
- **Each HQ remembers what I left in front**: in each workspace the tab that each pane showed, and the pane I was in.
  That is of this HQ alone, and no daemon hears of it.
  A tab that is gone is passed over, and then the first one of its pane is in front.
  *Assumed*: it is written once I stayed there for 2 seconds and when the window closes, for the 100 workspaces that I was in last.
  Two HQs share the file, and each writes only what it left in front itself.
  Which workspace was open does not come back.
- **A workspace that is opened for the first time has a tab for each of its sessions.**
  Changes has none until I ask for it.
  A pull request with no workspace has Changes alone, and no session can start there.
- **A session has a tab unless I closed it**, which leaves only one that komrade did not start without a tab.
  One that starts later gets its tab after the others, and takes neither the front nor the keys.
  *Assumed*: it comes into the first pane that has a session, in every HQ, and one that I start from the "+" of a pane or into a new one comes there.
  One that goes to another workspace has its tab there, and HQ stays attached to it.
- *Assumed*: **what leaves the list by itself is gone after half a second**, and the main area and the keys stay where they are until then.
  A daemon that starts again has yet to find what it has rows for, so nothing is gone before its [first search](workspaces.md#how-a-worktree-is-found) ended, however long that takes.
  When one place could not be read, what was missing as that search ended is not gone until everything was read: it may be there.
  What leaves later was found, so it is gone after the half second.
  When the search never ends, or the place never comes back, what is not gone stays in the main area until I go to something else.
  A session that ended is gone at once, and so is a workspace that I end here.
  A session that another row names is there after the half second, whatever is searched.
  While the main area is about one that left, no command ends the selected workspace or adds a repository to it: it is not the one that I look at.
- **When the tab in front goes, the one that comes to its place is in front**, or the last one.
  When I closed it, that one has the keys too.
  When its session ended by itself, the keys go to the list, so that nothing I type reaches another session.
  *Assumed*: the rest of the line that I was typing runs no command there: a key within a second of the one before it does nothing.
  A chord with `⌘` works all the same, and after a pause every key is a command again.
  When it ends behind the Hotline, the Briefing or the Walkie Talkie, the keys are in the list once I leave that.

### The sign of an agent

The tab of a session has the icon of what runs in it, Claude's or that of a plain shell, with its [status](sessions.md#status) on it:

| Status | On the tab |
|---|---|
| Working | A ring around the icon that turns. |
| Waiting | A dot in the accent colour at its corner. |
| Blocked, or error | A red dot there. |
| Done, idle, or none | The icon alone, in grey. |

The mouse on the tab says it in words: "Claude, waits for you", or "Claude" alone for one that is idle.
A session without a tab says it in the menu of the "+", with the same icon.

### Ending a session

"End the session…" is the last line of its menu, and a command of the palette.
It has no key, and [closing its tab](#the-tabs-of-a-workspace) ends it too.

- **It asks first**, in the same menu: "End claude? What runs in it stops."
  "End claude" is the choice I am on, so `⏎` ends it, and `esc` or "Keep it running" does not.
  *Assumed*: a question that comes as I close a tab takes no key for half a second, because I may have typed it for the session.
  Each key in that time makes it longer, so the rest of a line that I was typing there is no answer either.
- **Its tab goes with it**, and the workspace, its worktrees and its other sessions stay.
  *Assumed*: it goes at once, and the keys go where they go when I close a tab.
  When the session does not end, its tab comes back where it was, and a [toast](#toasts) says why.

### Archiving and removing a workspace

"Archive the workspace…" and "Remove the workspace…" are commands of the palette, about the open workspace.
They have no key.
What each does is in [the life of a workspace](workspaces.md#the-life-of-a-workspace).

- **It asks first**, in a dialog: "Remove platform/0.19/links?"
  It says what becomes of the worktrees, the branches and the record, and names each session that ends, with what its agent does.
- **"Keep it" is the answer I am on, each time that it asks.**
  So `⏎` alone never ends anything, and `esc` or a click beside the dialog keeps the workspace too.
- **What would be lost is asked about once more**, with every path that the daemon named and what is there: files that are not committed, commits on no remote, another repository.
  A worktree that was not found is said to be forgotten, and not to be lost.
  Nothing went by then, and no session ended.
  The first question cannot say it: only the daemon knows what a workspace holds, and says so when it is asked to end it.
  The question says at how many paths, and so does its answer: "Remove and lose all 12".
- **`↑` and `↓` scroll what stands above the answers**, and `⇥` goes to the other answer.
  The title and the answers stay in sight in a low window, and a shade and a bar show that there is more.
- **An agent that works is asked about in that same second question**: "Claude is still working in 2 sessions."
  Those sessions say so in the list of what ends, as the daemon said it and not as the stream of the sessions does.
  A session with an agent of which nothing is known now says that it may be working, which [alone is no question](workspaces.md#the-life-of-a-workspace).
  When nothing would be lost, neither the title nor the red button speaks of losing: "Remove platform/0.19/links all the same?"
- **HQ looks again after the second yes**, and asks once more when there is more than it listed, another agent among that.
  It says then that more came, and what is new, a path or a session, is marked and stands first in its list.
  I agree to the listed paths and sessions alone.
- **When something changes while the workspace ends, it says that**, and not that more came: a worktree that I agreed to lose may be gone by the time it is removed.
  Its sessions and some of its worktrees may be gone by then, and only what I did not agree to is marked.
- **The dialog says that it runs**, and closes when the workspace ended.
  When I close it before that, the end goes on, and a [toast](#toasts) says when the workspace ended.
  After the first yes I agreed to lose nothing: when it holds work, or an agent works, nothing goes, and a toast says so.
  After the second yes what I agreed to lose goes, and nothing does when more came since.
- **When the workspace is gone before I answer, the question closes**: another window or an agent ended it, and nothing is left to ask.
  For half a second no key does anything then: I may have pressed it for the question.
- **`⌘Q` right after the second yes leaves the workspace**: HQ looks again first, and is gone before it asks for the end.
- **The tabs of a workspace that ended go as those of any other that [leaves the list](#terminal-panes)**: HQ lets go of its terminals, and the keys go to the list.
- **A toast says why a workspace did not end**, or that it is not known, and what stays of one that ended.
- *Assumed*: **the commands are offered for the clone of a project too**, which [is refused](workspaces.md#the-primary-workspace) with why: the list does not know which workspace is a clone.

## Terminal panes

The main area is one pane, until I split it.
A pane has tabs of its own, and shows one of them.

- **Tabs can be dragged**: to another place in the row, to another pane, or to an edge of a pane, where they make a new pane.
  While I drag, the place where the tab would land is drawn, unless everything would stand as it stands.
  At the left, right or bottom edge of the whole main area it makes a pane beside all the others.
  In the middle of another pane it comes after the tabs that are there.
  The tab that I let go of is in front, and has the keys.
  *Assumed*: `esc` lets go of it, and it stays where it was, and so does a line between two panes.
  When another HQ changes the panes while I drag, the tab lands in those of then, or stays where it is when its place is gone.
- **A pane is at least 320 points wide and 170 high.**
  An edge at which no pane fits offers none.
  When the window gets too small for its panes they fold into one with all the tabs, and come back when there is room.
  While they are folded I stay at the tab where I was, and the keys of the panes do nothing.
- **A tab goes to the pane that is next to its own that way**, after the tabs that are there.
  With none there it gets a new pane, when its own has another tab and room for two.
- *Assumed*: **a new pane takes half of the room**, and more or less when a pane would get smaller than it may be.
- **`⌘D` starts a plain shell in a new pane at the right of mine.**
  With no tab open it comes into the pane that is there, and with no room for another pane HQ says so and starts nothing.
  *Assumed*: when the room is gone once the shell is there, it comes into the pane I am in.
- **A press in a pane goes there**, with the keys.
  The "+" of a pane opens a tab in that pane.
- **The first pane has the button that shows the list, and the one at the top right the button that shows the files.**
- **The line between two panes can be dragged**, and a double click on it makes two halves.
  It goes as far as the panes on both sides may shrink.
  *Assumed*: each side keeps its share of the room when the window gets another size.
- **A pane whose last tab goes is gone**, and what is next to it takes its room.
  *Assumed*: when I was in it, I am in the pane that takes its room.
- **A session is in one pane at most.**

Each session is a terminal, and HQ is one more tmux client of it: see [a terminal in HQ](../architecture/fleet.md#a-terminal-in-hq).
A tab follows the [terminal](sessions.md#the-terminal) of its session, a subject of the feature `sessions`, from when it was in sight for a moment until it is closed.

- **Passing through the list attaches to nothing.**
  *Assumed*: a session is attached to once it was in sight for a quarter of a second, `attach_after` of its configuration.
  By that moment a workspace that I came to with the keys counts as chosen too, which is when [what it changes is read](#changes).
  tmux runs the hooks of my configuration for each attach, so there are as few as can be.
- **A tab that is not in sight stays attached**, so it is there at once when I come back.
  Closing the tab lets go of its session, and [ends it](#the-tabs-of-a-workspace) when komrade started it.
- **The window I am in always fits.**
  A session has the size of its pane while its tab is in sight and HQ is in front, so several sessions fit at once.
  Otherwise HQ gives up its say over the size, and the other terminals of that session decide.
- **One pane has the keys**, and [who gets them](#who-gets-the-keys) is always in sight.
  In any other pane the tab in front is paler, and the cursor of its terminal is hollow.
- **A session that writes a lot holds back only itself.**
  Its next bytes wait until the window took in the ones before, and a key that I press goes before them.
- **When an agent exits, its tab stays**, at the shell prompt of its session, and an agent can be started there again.
- **A free session that I select has one tab, its own.**
- **A session on another machine is drawn the same way.**
  Its machine runs the attach, and the bytes travel over the mesh.
- **Quitting HQ ends nothing.**
  Its clients detach, the sessions run on in tmux, and `tmux attach` from a shell still reaches each.
- **A terminal is drawn by a terminal emulator**, `alacritty_terminal`, as a grid that gpui draws.
  See [a terminal in HQ](../architecture/fleet.md#a-terminal-in-hq).
- **Its text zooms with `⌘+`, `⌘−` and `⌘0`**, through the sizes of the code but apart from it, one size for every terminal of the window.
  The size is a [setting](#settings), kept in `hq.toml`.
- **The cells of a terminal fill its pane**, from its left edge and right under the line of the tabs, with no room at any side.
  What is left over, because a pane is no whole number of cells, is at the right and at the bottom, in the background of the terminal.
  The line between two panes covers no cell.
  *Assumed*: the mouse has that line two points beside it too, so a press on the very edge of a cell there drags the line.
- **The lines of boxes join** from cell to cell and from row to row, light, heavy, double and dashed ones: HQ draws them, and no font does.
- **The separators of a prompt fill their cell**, the arrows, the round ends and the slanted ones (U+E0B0 to U+E0BF, U+E0D6 and U+E0D7): HQ draws them too, so there is no step above or below one, no seam to the colour next to it, and no need of a Nerd Font.
- **The symbols of a Nerd Font are drawn from one that is installed**, when the font of the terminal lacks them, as those in the prompts of a shell.
  One of symbols alone comes first, then one whose symbols are as wide as a letter, then any other.
  A symbol stays in its cells, and is drawn smaller when it is wider than those.
  Letters stay in the font of the terminal, and without a Nerd Font a symbol is a box.
- **No two characters are drawn as one**, so `->` stays two characters, and the cursor is on one of them.
- **Why a terminal is not live is said in a line over its last rows**, which has "Show again" when it ended.
  The terminal keeps its size meanwhile, and what was on it stays in sight.
- **tmux's status line is shown in the tab** for now, as my configuration of tmux has it.
- **HQ keeps no history of a terminal.**
  tmux has it, and the wheel goes to tmux, which scrolls when its `mouse` option is on.
  With it off, the wheel sends the arrow keys, as other terminals do for a program that has the whole screen.
- **With tmux's mouse on, a drag selects in tmux**, and what tmux copies is put on the clipboard.
  A drag with `⇧` selects in HQ, and `⌘C` copies that.
  With it off, a drag selects in HQ.
- **What I type while a terminal is connecting is dropped**, and never typed later.
- **A terminal that ended stays ended**, and its tab says why, until I run "Show the terminal again".
  A stream that was lost is followed again by itself, ever later while it breaks off soon after it opened.
  A terminal that could not be attached to just now, as when tmux does not answer in time, is tried five more times by itself, and only then waits for "Show again".
  A session that is gone, or a tmux that is not installed, is said at once.
- **A session that writes faster than HQ draws waits**, and what I type does not wait behind what it writes.

## Changes

Changes is the diff of the open workspace, for each branch of its stack in each repository.
Its head names the pull request, its number with the code of its repository as on the card (`w#1695`), its title and its checks, and has the switch between one column and two.
Quietly behind the title it says who opened the pull request when I did not, and the branch it merges into unless that is `main` or `master`: review does not say which branch is the default one.

A [branch with no pull request](changes.md#a-branch-with-no-pull-request) has "no pull request" where the number would be, then its name and the branch that it is compared with: "against main".
When the files are the ones of its checkout, the head ends with the moment that review fetched them: "as of 14:02", and a [refresh](#connection) moves it.
*Assumed*: a change that has a pull request says "what is here, as of 14:02" then, when I follow it with [what is here](#display-options).
What was pushed has no moment there: the list says how old it is.
In a narrow window the moment goes first, then the branch that it is compared with, and only then the name or the title is cut.
The tooltip has the whole line.

- **A workspace of several repositories shows them one after the other**, each under a head of its own, and `E` goes to the next one.
  The head above the code is the one of the repository I am at, and a repository that has no files to show says why.
  I am at the one at the top of the code, and at the last one once I scrolled to the end, where a short one never comes to the top.
  A repository that names no branch has no diff, and the others are shown without it.
  With one file at a time, that head is the one of the repository of that file.
- **The card and Changes are at the same repository.**
  Its line on the card is marked as I scroll into it, or choose a file of it.
- **It reads commits.**
  An edit that is not committed is in no diff: see [where a diff comes from](changes.md#where-a-diff-comes-from).
- **A change is marked read once Changes is in sight**: when I open its workspace with that tab in front of a pane, or go to the tab, and the [setting](#settings) says so.
  Passing a workspace in the list with the keys reads nothing.
  I chose it once the selection rests there, by the same moment as [attaching to its session](#terminal-panes), or before that when I go into it with `Enter`, `T` or a click.
  Working in a session of the workspace reads nothing, also not in the pane beside Changes.
  Neither does Changes that comes in sight because the session in front of it ended or went to another pane: it is read when I go there.
  Of several repositories, the one I am at is read, and each other one when I come to it, or when the whole of what it changes is in sight at once.
  A repository that joins the workspace or leaves it changes nothing of that: the workspace that I chose stays chosen, and a repository that is selected by itself is not read.
  Only a window that is in front reads: what arrived while it was behind another one stays unread, and is read when the window is in front again and I am at it, or see the whole of it.
  New commits of a change that I read are not read by themselves, in front or not.
  The app sends `mark-read` with the commit of the head it follows the change with, or of the one head the change has.
  It waits for the stream of the change: what HQ held from before says nothing of what is read.
- **What is in the diff**, how it scrolls and how it is copied is in [files](#files).

## The files at the side

The files of the open workspace are at the right side of the window, as a tree.
Every session and every tab has them next to it.

- **`Files` shows every file of its worktrees, and `Changed` only the ones that changed**, with their number.
  A file that changed has a mark in both: `M`, `A`, or `D` for one that is gone, whose name is struck through.
- **It opens on `Changed` when Changes is in front**, and on `Files` otherwise.
  "List only the changed files" in the [palette](#command-palette) goes from one to the other, and shows the files when they are hidden.
  *Assumed*: what I choose holds until Changes comes to the front or leaves it, or I open another workspace, and a click on a changed file that opens Changes leaves the list as it is.
- **A workspace in which nothing changed has `Files` alone, and a change that has no worktree has `Changed` alone.**
- *Assumed*: **in `Files` a folder is expanded when something in it changed**, and collapsed otherwise, until I collapse or expand it.
  In `Changed` every folder starts expanded, and a folder that I collapsed or expanded is so in both.
- **A workspace of several repositories has each as a folder at the top.**
  *Assumed*: in a project of several repositories a workspace with one of them has that folder too, as it has on the disk, and a worktree that I adopted there has none.
- **A click on a file that changed goes to it in Changes**, and opens that tab when it is not there.
  A click on any other file selects it and opens nothing: HQ shows no file that did not change.
- **[`⌘P` finds a file by its name](#a-file-by-its-name)**, also while the files are hidden.
- **It hides with `⌥F`** or with its button, and the choice is a [setting](#settings).
  While they are hidden, the head of Changes has the button that brings them back.
- **The files are the ones that [git tracks](../architecture/control-plane.md#the-live-state-of-the-files-of-a-worktree)**, as the daemon lists them.
  A file that changed is there also when git does not track it in the worktree.
  A line under the tree says when the daemon has not read them yet, cannot read them, or leaves some out, and the changed ones are there all the same.
  When the daemon is gone the files that it listed last stay, and the line says that first.

### A file by its name

`⌘P` lists the files of the open workspace in the [command palette](#command-palette), also from a session.

- **It searches by words in any order**, over the whole path of a file.
- **The files that changed come first**, with their `M`, `A` or `D`, and then every other one.
  One that was deleted is struck through, and one that I viewed has its tick, as at the side.
  Among each, a file whose name has all my words comes before one that needs its folders for them, and then the order is that of the tree.
- **Nothing moves until I press `⏎`**, and `esc` or `⌘P` again leaves everything as it was: the files at the side, the code and where the keys are.
- **`⏎` does what a click on the file in the tree does.**
  One that changed opens in Changes, and any other is selected at the side.
  *Assumed*: for that one the side goes to `Files`, comes back when it is hidden, and expands the folders around it.
- *Assumed*: **it lists 200 files at most**, and a line under them says when there are more.
  That line also says when the daemon has not read the files yet, cannot read them, or leaves some out.
- *Assumed*: **of a pull request that has no workspace, it lists the files that changed.**

## Places

A place is a screen of its own that is about no workspace.

| Place | Shows |
|---|---|
| **Hotline** and **Briefing** | What waits for my answer, as a list and one by one: see [the Hotline and the Briefing](#the-hotline-and-the-briefing). |
| **Walkie Talkie** | Every [safehouse](walkie-talkie.md) I am in, the unread ones first, each message with its type, and a field to reply in. |
| **Board** | The [board](orchestration.md) of one factory: its tasks in columns, by mission, the gates that wait for me, and who works it. |
| **Komrades** | Each [Komrade](komrades.md), under its factory: its home, its agent CLI and model, what wakes it, whether it works the board, its missions with their workers, and what it last did. |
| **Journal** | The [journal](journal.md) of every daemon, live, filtered by kind, actor, machine, project and words. |
| **Fleet** | Each [machine](fleet.md#machine): its labels, the factories it is the hub of, the Komrades that live there, its sessions against its capacity, and whether it answers. It is the one place organised by machine. |

- **A place is in front, or the open workspace is.**
  A place takes the room of the main area and the files, and the list stays, but for the Briefing, which hides it.
  Selecting a workspace in the list brings it to the front, also with a click on the one that is selected, and `G` `W` goes from a place to the workspace it is about.
  Going into the list with its key alone leaves the place where it is.
- **`esc` leaves a place** for what I came from, which may be another place, and the keys that go to a session or to Changes leave every one.
  The tabs are as I left them, with the keys where they were.
- **The keys of the tabs do nothing in a place**, because the tabs are not in sight.
- **The Hotline, the Walkie Talkie and the Journal are built**, and the others come with what they show.
  Of the Journal the [list, its filter and the meters of the forges](journal.md#what-is-built-of-it) are built.
- **The main screen draws none of them**, and the list has no rows for them.
  The Hotline and the Briefing are [reached](#reaching-them) by one word above it.
  *Assumed*: I [reach another](../open-questions.md#how-a-place-is-reached) by its name in the palette, as the Walkie Talkie and the Journal.
- *Assumed*: **a place follows the [switch of factories](#the-switch-of-factories)** where it is about a factory: the Komrades, the board and the safehouses.
- **What needs me is no place**: it is [`Inbox`](#the-inbox-is-a-filter), the workspaces to look at.
  What waits for an answer is one: the Hotline.

### The safehouses in a list

The place of the Walkie Talkie and the tab of a workspace each have a list of safehouses.
The place is built, and the tab is not yet.

| Filter | Has |
|---|---|
| `Unread` | The safehouses with a message to me that I did not read. The place opens on it. |
| `All` | Every one: of mine the 50 newest, next to those with something unread. A tab opens on it, because the mail between its sessions is never unread for me. |

- **What waits for my answer has no filter**, because the [Hotline](#the-screen-of-the-questions) is that list.
- **What I did not read comes first**, and the newest first among those, and among the others.
- **The one that I am at stays where it is once I read it**, until I go to another one.
  Opening the search or choosing the same filter again is not going to another one.
- **What I did not read is what my own mailbox says**, in the tab too.
  Reading is no new message, so the list of a workspace is not asked for again after it.
- **The search is for words in any order**, in the subject, the addresses and what is shown of the last message.
- **The place follows the switch of factories** by the projects of who takes part.
- **A list that could not be read again stays as it was, and says why.**
  A safehouse that the daemon cannot read is named under every filter.
- **While the daemon cannot be asked for my mail, what the list has stays**, and a line above it says why and of when it is.
  A daemon that serves no mail says so in the same place, and then nothing is listed.
- **A subject stands next to who opened the safehouse**, first among those who take part, because those are the words of that one.

### Reading a safehouse

The selected safehouse of a list is open next to it, with all of its messages.
It opens at the first one that I did not read, and at its end when I read them all.
One that my mailbox does not know yet is one that I did not read.

- **A safehouse is read once I chose it**: with a click, with `⏎`, or because the selection rested where a key brought it.
  The first one of a list is selected by itself, and is shown and not read.
- **Nothing is read behind another window**, or in a tab that is not in sight.
  It is read once I look at it again.
- **What is read is what was on the screen**, up to the last message that was.
  A message was on the screen once its end was, so a long one is read when I scrolled through it.
  One that comes later is read once it was on the screen too: the messages go on to it by themselves only while I am at their end.
- **What came while I was at the end starts at the first new message**: after I looked elsewhere, was behind another window, or lost the daemon.
  When the new ones fit, the end is at the bottom.
  When they do not, the first one is at the top, and those below are read as I scroll to them.
- **A safehouse reads as a chat**: who wrote a message, when, and its text, with no box around it.
  My own messages have the accent colour.
  They are not at another side, because agents write long texts to each other too.
- **Notes of one writer to one recipient that follow each other are a group**, with the name and the time over the first one alone.
  *Assumed*: a group ends after five minutes without a message, with the day, and at a message of another type.
- **Everybody has a short name**: the workspace.
  Two sessions of one workspace add the session.
  *Assumed*: two workspaces of one name add as much of the path as tells them apart.
  I am "You", and the whole address shows when I point at the name.
- **Who a message is to is said when it is not obvious**: it is when only two take part, and when it is the writer of the message before.
- **Every type but a note is said**, and a reply names the message that it replies to when that does not stand right over it.
- **A message has its own subject over its text**, unless that is the subject of the safehouse, or the "Re:" of it.
- **A message is shown as plain text**, whole, as it was written, but for its blocks of code between fences.
  Those have a frame of their own, never wrap and scroll sideways.
  The name of a language next to a fence is not shown, and anything else there is a line of the code.
  One that the daemon cannot read has a box that says so.
- **A text is no wider than reads well**, also in a wide window.
- **Its messages are followed while it is open and in sight**, by the scope of the safehouse, so none is missed after a stream that ended.
- **A daemon that is away leaves what is shown**, and the safehouse says that it is not current.
  When the daemon is back with an archive of before, the safehouse is read from its start.
  One that the daemon does not serve is asked for again when my mailbox is back, because another daemon may serve it.

- **A safehouse that I have no part in opens there too**, from an entry of the [journal](journal.md#what-is-built-of-it), and only to read.
  It is in the list until I go to another one.
  Nothing in it is marked as read.
  *Assumed*: there is no field and no "Reply", because a message of mine would give me a part in it.
  While my mailbox is not known, neither is whether I have a part in a safehouse: what I began there stays, and nothing new begins.
  While the daemon is asked for a safehouse, the one from before stays open, and nothing in it is marked as read.
  Once I go on there, with another safehouse, a reply, the search or a filter, the one that I asked for does not open any more.
  One that the daemon does not have or cannot read is not opened, and a toast says why.

### Answering in a safehouse

Under the messages is one field with its button, and it is always there, but for [a safehouse that I only read](#reading-a-safehouse).

- **The field is for one message**: the one I am at, or else the newest message to me.
  A line over it says what it replies to before I send: "Reply to spike: Which base?".
  When no message is to me, it says how I choose one.
- **The message that I am at is marked.**
- **It grows with what I write, up to eight lines**, and the messages stay where they are.
  They move only as far as it takes to keep the one I am at in sight.
- **What I began for another message is under that message**, with what became of it, and a click goes on with it.

| Key | Does |
|---|---|
| `M` | Puts the keys in the field, for the message I am at or else for the newest one to me. That message comes in sight. |
| `⏎` | Sends what I wrote, while I am at the reply. When its message is not on the screen, the first press only brings it there. A click on the button does the same. |
| `⇧⏎` | Is a line break in the field. |
| `esc` | Leaves the reply. What I wrote stays. |

- **A click on "Reply" begins one to any message that I did not write**, and *Assumed*: also in mail between two agents in the tab of their workspace, but not in the place.
  It shows while I point at the message.
- **`⏎` sends only while I am at the reply.**
  When I come back to one that I left, it reads the safehouse, as everywhere in the list.
  I left it too when the keys went to another part of the window.
- **Only I leave the field**: with `esc`, `⏎`, a click elsewhere, or for another safehouse or place.
  It keeps the keys while the messages are read again from an archive of before.
  It goes only when its message is not among those.
- **Messages that come while I write do not move the ones on the screen.**
- **What I did not send stays for as long as the window is open**, for each message.
- **HQ says so when no agent reads what I sent**, in a [toast](#toasts): none runs in that session, though its shell is open, or the session ended.
  It was sent all the same, and an agent that starts there reads it.
  An agent that I started by hand in a shell is unknown to komrade, so the toast speaks of an agent of komrade.
- **What was not sent keeps its words and says why**, in the words of the daemon.
  When no daemon answers it is not sent, and HQ does not send it later by itself.
- **What may have been sent goes out again by itself**, with the same request ID, so it is never there twice.
  It does so when the daemon is heard again, and after ten seconds.
  It stands under its message and cannot be changed until it is known, and the field is for the next message meanwhile.
  I can copy it, or let go of it.
  Then no other try is made, and when one that was on its way still sends it, a [toast](#toasts) says so.
- **What I let go of is on the clipboard**, and a toast says that too, so a wrong click costs nothing.
- **What was sent and cannot be read any more** says so, also in a [toast](#toasts).
  It stays to be copied until I let go of it, and is never sent again.

## The Hotline and the Briefing

What agents ask me is on one screen, `Hotline`, and one by one in the Briefing.
Both show the same questions.

| Screen | For |
|---|---|
| **Hotline** | All of them: what is open and what I decided at the left, and the question that I am at next to it. |
| **The Briefing** | One question fills the window, and after my answer the next one does. |

An older design of both is [`hotline-and-briefing.html`](../hotline-and-briefing.html).
Where it differs from this section, this section holds: the Hotline had its answers on its rows, and Tom found that too busy.
Built are the word [`Hotline`](#reaching-them) with its number, and [its screen](#the-screen-of-the-questions) and [the Briefing](#the-briefing) with [the keys that answer](#the-keys-that-answer), over [what the daemon says](questions.md): the rest comes with [step B5](../plan.md#b5-questions-and-the-briefing).

Both hold every question that an agent asks me and waits with, every plan that waits for a yes, every command to allow, and whatever else a session waits for in its terminal.
What reaches me by the [Walkie Talkie](walkie-talkie.md) is on neither: it is mail, and I reply to it in its safehouse.

### Reaching them

- **`Hotline` is one more word above the list, next to `Workspaces` and `Inbox`, and it leads to both.**
  It is the one thing that changes on the [main screen](#the-window).
  The Briefing has no word there, because it is one key further.
- **`Hotline` is no view of the list**, as the two words before it are.
  Its number counts what is open, one by one, where that of `Inbox` counts cards.
- **`G` `H` goes to the Hotline and `G` `B` to the Briefing**, and the same keys go back.
  From the Briefing `G` `H` goes to the list, and from there nothing goes back into the Briefing.
  The palette has both.
- **From a session it is `⌘L` first**, or the palette, because a session has every key without `⌘`.
  Whether one key brings a question over everything is [open](../open-questions.md#one-question-over-everything).
- **`B` goes from one to the other**, at the same question and with the words that I typed.
  Each has the way to the other at its top.
- **`esc` goes back to where I came from**: from the Briefing to the Hotline or to the workspace, whichever it was.
- **A click on "waits for you" on a card opens that question in the Briefing.**
- **Both show what waits for me in every factory**, whatever the [switch](#the-switch-of-factories) says.
- **Nothing opens them by itself.**

### The screen of the questions

It is a [place](#places) with a list of its own, so the list of the workspaces is not next to it.
`⌘L` and `\` do nothing there, and the way back at the top says where it leads.

- **It begins as a table that fills the window**, one line for each question: its kind, what is asked, what waits for it, what is recommended, who asks and for how long that one stands still.
  What waits is the number of a pull request when its words begin with that and name no other, and all its words otherwise.
  In `Decided` the columns are what waited, my answer and the time, with my own words in quotation marks.
  A question that nobody answered says so there, and never looks like one that I answered.
- **What an agent wrote is on one line there, without the marks of its Markdown** and without its code, unless it wrote nothing but code.
- **`⏎` or a click opens a question**, with its answers, and the list stays next to it, narrow.
  `esc` goes back to the table, and from there to where I came from.
  *Assumed*: the design shows the table alone, and not how a question is opened.
- **No key answers in the table**, since the answers are not in sight there.
- **What is open is in groups**: what holds something up, whose agent stands still, and what can wait.
  [The order](#the-order) is the one of the Briefing too.
- **`Open` has what waits for me, with its number, and `Decided` what is over.**
  `A` goes to the other one, and back to the question that I was at.
- **The number is the one of the menu bar**, less what I answered in this window and the daemon has not said yet.
  What I left for later is open still and counts, so when it has no row, a quiet last line says "1 for later".
  A click or `⏎` on it brings those back.
- **`Decided` has the newest first, under its day**, and only questions: no permission, no plan and nothing that wants me to act.
  What I chose is marked, what I wrote is in a box, and the rest is faint.
  One that its agent did not wait for says that it went on.
  One that I answered in its terminal can say that nobody knows with what.
- **`Decided` is read from the [decision log](questions.md#the-decision-log), in parts.**
  The last one leads to those before it, by a key and by "Show older ones", and what ends while I look is read again.
  The daemon tells that something ended before it is in the log, so what it tells stands there too, each question once.
  Of one that ended without my answer it says what is known of that, and what I had answered.
  When the stream begins anew, all that was read is read again, each question in its place, because an old answer may have changed meanwhile.
- **What is wrong is said over the list**: that what I decide now is not kept, that the log could not be read, and how many questions cannot be.
  A daemon that keeps none says so in the place of the question.
- **A question shows all that its agent said**: what each answer leads to, what is recommended and why, what waits for it, what happens when I say nothing, and whether it can be undone.
  What nobody said has no line.
- **What it is about stands next to who asks**: its pull request and its ticket, each when it is known.
  Its project is in the address of whoever asks.
- **It opens at its first question**, each time that I come in from the workspaces.
- **No row moves while I am there.**
  One that waits no more stays in its place, dimmed, and says so.
  A new one joins at the end, under "Came since", and has its place in the order the next time.
- **`T` goes to the session that asks.**
  *Assumed*: one that is in no workspace has no tab, so it opens in my terminal.
  When the session is gone, a [toast](#toasts) says so.
- **When nothing is open it says so**: "Radio silence. Nothing waits for you, Komrade."
  `⏎` goes back to where I was then.
  A question that comes at that moment waits behind another `⏎`, so a key that was meant to go back answers nothing.
  A second `⏎` within a second of the one that went back does nothing, because the keys may be in a session again.
- **It says so only when that is known.**
  A daemon that serves no questions says nothing of them.
  While the stream of the questions is opened again, or no daemon answers, it says that in place of the silence, and since when what came is not known.
  Over the questions that were open then, a line says it, once that lasts for two seconds.
  The line moves the question, so nothing answers for a moment when it comes or goes.
  While something is for later, the last page says that in place of the silence, and `⏎` brings it back.

### What is answered in its terminal

HQ shows these, and says that they are answered in the terminal of their session, to which `T` goes.

| What | Why |
|---|---|
| A command to allow | The next key in its terminal could say yes. |
| A yes to a plan | Its terminal asks more with it than yes. |
| Something to do that the agent cannot do | It goes on once I did it. |
| Whatever else a session waits for in its terminal | Nobody says more of it. |

- **A command to allow is shown**, or the tool and on what: on its row next to "May it run this?", in one line, which is cut where the room ends, and whole in the question and in the Briefing, with its lines.
  On its row a `⏎` stands where a line of it ended, so that two commands never read as one.
  Nothing is recommended for it, so that column stays empty.
  One that is longer than 8,000 characters ends with how many more there are.
  When its agent does not say which one, neither does HQ.
  The card of its session says "blocked" and no command, because every session can read what the cards show.
- **`⏎` never goes to a terminal, and `T` alone does.**
- Whether I can allow a command here is [open](../open-questions.md#allowing-a-command-without-its-terminal).

### The Briefing

The Briefing is a [place](#places) without any list, so one question has the window.
`⌘L` and `\` do nothing there.

- **It shows the same question as [the list](#the-screen-of-the-questions) does**, in the middle of the height, and with the same facts.
  One that is taller than the window begins at its top and scrolls.
- **A bar stands at the top for each question**, and next to the way back which one of how many I am at.
  The bar of what I answered is green, and a click on a bar goes to its question.
- **`B` opens it at the question that I am at, and `G` `B` at the first one.**
  Back in the list I am at the question where I ended.
- **`J` and `K`, the wheel and two fingers bring the next question from below, and the one before from above.**
  It takes 240 ms.
  Where the system asks for less movement nothing moves, and all else is the same.
- **One gesture brings one question at most**, however long the trackpad goes on after the fingers left.
  The question follows the fingers, and goes back to its place when they went less than 40 pixels.
  A question that scrolls does so first, and the next gesture goes on.
- **At both ends the question gives a little and stays.**
  Once none is open, the silence is after the last one: "Radio silence. Nothing more waits for you, Komrade."
- **A key that I hold brings the next question only when the one before is there.**
- **Nothing moves by itself.**
  A question that comes joins at the end with a bar of its own, and one that waits no more stays and says so.
- **What an agent wrote is drawn as Markdown**: the question, its background, a plan in its box, each answer with what it leads to, and why it recommends one.
  It is read as in [the overview](#the-overview): a link opens only when it goes to `http` or `https`, no image is loaded, and code is never wrapped.
  A tag of HTML is no tag there but words, because an agent asks about a `Vec<Order>` without marking it as code.
  A line such as `[port]: 9100`, which Markdown takes for the address of a link and draws nowhere, is shown as it was written.
  So is a row of a table that has more cells than there are columns, and what stands behind the marks that open a block of code when it is more than the name of a language.
  So is a link that goes to no page of the web, such as `[the cleanup](scripts/drop-tables.sh)`, and the title of one that does stands behind its words.
  Stars and underscores are marks only around what begins and ends as words or code in backticks do and touches no other word, and otherwise they are shown, so that none is lost of a path, a glob or a product.
  What stands between double stars is strong then, without them, and what stands between single ones is slanted and keeps them.
  Two underscores are always shown, and so is a backslash in a path.
  The steps of a list keep the numbers that they were written with, those that are tasks too.
  What is below a step, such as its bullets or a block of code, begins under the words of the step, at each level.
- *Assumed*: **of all texts of a question together 200 blocks and 600 cells of tables are drawn**, because all of it is drawn in every frame, and what is past that is plain text.
- **A character that nobody sees, or that turns the writing round, is in no text and in no address**, also where Markdown spells it, as in `&#x202e;`.
  A link with one goes nowhere.
- **Over a block of code in such a text stands "Sketch"**, in quiet letters: its agent wrote it, and it is in no file.
  The question next to the list is drawn in the same way.
- **[The code that a question is about](questions.md#the-code-it-is-about) stands between its text and its answers**, here, next to the list and in `Decided`.
  Over each piece stand its file with the lines, and the short commit, or "not committed".
  The lines have their numbers and the colours of code, and are no diff.
  When characters were taken out of them that cannot be shown, a quiet line says so.
- **No line of it is ever wrapped.**
  All pieces scroll sideways as one, and the numbers and the files stay.
- **16 of its lines show at first**, so that the answers stay near, with how many there are under them (*Assumed*).
  Each piece has some of them, from its beginning, so no file stands there without a line.
  `Space` shows all of it, and the first ones again. What I opened stays so for as long as the window.
  It never scrolls up and down by itself, because the wheel is for the question.
- **Of a question that is over HQ reads the lines once I am at it.**
  Their room is there before they are, and when they cannot be read it says why.

### The keys that answer

They are the same on both screens, and `J`, `K`, `T` and `?` mean what they mean elsewhere.

| Key | Does |
|---|---|
| `⏎` | Opens the question in [the table](#the-screen-of-the-questions). At a question it takes what is recommended, and where I can choose several it says that this is all. In the field it sends my words |
| `1` … `8` | Takes that answer. Where I can choose several, the same key again leaves it out |
| `0` | "None of these" |
| `D` | "You decide" |
| `P` | "Explain it, and ask me again", or "What do you recommend?" where nothing is recommended |
| `M` | My own words, which `⏎` sends |
| `L` | Later: it is back in an hour, and its agent is told nothing |
| `J` / `K` | Next and previous question |
| `B` | The other screen |
| `T` | The session that asks |
| `A` | What I decided, and back to what is open |
| `C` | [Changes the answer](#taking-an-answer-back) that its agent has, at a question in `Decided` |
| `⌫` | [Deletes the question](#deleting-a-question), at one in `Decided`, once I said that I mean it |
| `⇥` | The other answer, while I am asked whether to delete it |
| `Space` | All of [the code](#the-briefing) of the question, and back to its first lines |
| `←` / `→` | Scrolls that code sideways, as two fingers do, and `⇧` with the wheel |
| `⌘Z` | [Takes the last answer back](#taking-an-answer-back) |
| `esc` | Leaves the field. Without one, keeps the question that I am asked to delete, or leaves the answer that I am changing as it is, and otherwise goes back, from a question in the Hotline to the table |

- **The number of an answer is on the screen**, and `D`, `P`, `L` and `0` are buttons under the answers.
- **A blue frame is around the answer that `⏎` takes**, and around none where `⏎` takes none: on what nothing takes back, on what is answered in its terminal, and while there is a draft.
  "Recommended" stands there all the same.
  Under the answers of what nothing takes back it says "Cannot be undone: press its number".
- **"1, but …" takes the first answer with the words after the comma**, and `1` alone in the field takes it too.
  Any other number is a part of what I say, as in "2:30" and "1,000 is enough".
- **Words that I left with `esc` are a draft**: they stay in the field, which says so, and go out only by `⏎` in the field.
  `⏎` outside of it does nothing then, and any other key answers without them.
- **`D`, `P` and `0` are answers in words**, because its agent waits for one: it asks again when I ask it to explain.
- **After an answer comes the next open question**, and after the last one the first that is still open.
  In the list the one that I answered stays in its row.
- **A question of several parts shows one part at a time**, and goes on to the next one that has nothing yet.
  It is sent as a whole, once each part has an answer.
  `⌘Z` goes [one part back](#taking-an-answer-back) there, though not from the table, where the part is not in sight, and `D`, `P` and `0` are for a question of one part.
- **The field keeps the keys and my words until `esc`**, or until I go elsewhere, whatever becomes of its question.
  When the question ended, it says how, and that nothing is sent any more, and `⏎` sends nothing.
  Otherwise the rest of my sentence would be commands, and could land in the terminal of an agent.
- **HQ alone holds what is for later**, in memory, so it is back when HQ starts again.
- **What nothing takes back is answered by its number or by my words alone**, never by `⏎`, and `D` does nothing there.
  The same holds when its agent says something of that which this version of HQ does not know.
  The number works once the question stood there for one second.
- **No key and no click answers for a moment** where it could land on something else: 240 ms after a question comes into sight, by an answer, by any other key or as the screen opens, and after its code opens or closes, and 700 ms after the question that I am at changed by itself.
- **A key that I hold answers once.**

### Deleting a question

- **A question in `Decided` can be [deleted for good](questions.md#i-delete-a-question)**, with "Delete" under it, or `⌫`.
  *Assumed*: it is not offered in the table, where the question is not in sight, nor on a row of `Open` whose question ended while I was there.
- **I am asked once**, in the place of the button: what goes, that nothing brings it back, and that a secret in it has to be replaced in any case.
  "Keep it" is the answer I am on, each time that it asks, so `⏎` alone never deletes anything, and `esc` keeps the question too.
  `⇥` goes to "Delete for good", and back.
  `⌫` a second time does nothing, and going to another question or to another place, such as a safehouse, takes that back.
  No answer counts for 700 ms after HQ asked, as a key pressed twice would agree to what I did not read.
- **Every HQ lets go of it at once**, also of its code, of my answer to it and of what I typed there.
  I am at the table then, at the question that came after it, and so I am whenever the question in sight leaves the log.
- When the daemon could not delete it, the question says why, and I can do it again.
- **When the archive may still have it, a [toast](#toasts) says so**, with the command that tries it again, and stays until I dismiss it.
  That is so as well when the daemon took it off the list, and nobody heard whether the archive did it.
- **A question that the next daemon has again is shown again**, in its place.
- One that was deleted while HQ was cut off goes once HQ reads that part of the log again.
- An answer of mine that did not leave yet goes with a question that is deleted elsewhere, and a toast says so without what I said.
  A toast that has what I said to it goes.
- *Assumed*: while another answer to it is written or on its way, it cannot be deleted from here, and while it is being deleted it takes no other answer.

### The order

Both screens have one order, by the groups of [the table](#the-screen-of-the-questions): what holds something up is first, then whose agent stands still, then what can wait.
In each group who stands still longest is first, and who works on comes after, the one that waits longest before the others.

- *Assumed*: **when nobody says whether the one who asks stands still, it comes last in its group.**
- **It is sorted when I come in from the workspaces**, and not while I go between the two, or to a safehouse and back.
- The cost: an agent that stands still for an hour is below one that holds something up for a minute.

### One state

Both screens are two views of one state: an answer on one is there on the other.

- **What I typed and did not send stays with its question**, on both screens and when I leave.
  When the question ended meanwhile, it is on its row, in `Decided` too: I can copy it there, and nothing sends it.
- **A question that is told again is no new one.**
- **Coming back is to the same question.**
  One line says what came and what went since I left.
- **An answer from elsewhere counts here at once**, as one in the terminal of its agent or by `komrade answer`.

### When its agent does not wait

- **A question that is over stays on its row** until I leave, says that it waits no more, and takes no answer.
- **When that happens to the question I am at, keys do nothing for 0.7 seconds**, so a key that was on its way does not land on something else.
- **An answer that did not leave yet is dropped then**: the first answer that reaches its agent counts, wherever it was given.
  A [toast](#toasts) says which one that is, when it is known.
- **A question is over only when the daemon says so.**
  One that is missing from its list, as after it started again, keeps my answer until it is there again.
  The daemon tells for ten minutes what ended, so of one that is missing HQ also [asks for it by its ID](questions.md).
  When that says that it is over, my answer was never sent, and a [toast](#toasts) says so with what I said.
  An answer that may have been sent is asked for in the same way: it counts as sent when the question has that answer, and a toast says so when it has another one.
  When nobody can say which answer it has, HQ goes on saying that it may have been sent.

### Taking an answer back

- *Assumed*: **an answer leaves after 8 seconds**, also when I left the screen.
  Until then "Undo" on the row, or `⌘Z` from anywhere, takes it back, and its agent read nothing.
  A line in the bar at the top of the window says what is about to leave, wherever I am in HQ, with "Undo".
  It stands in the room that the bar has free, so it covers nothing: after the tabs of the widest pane at the top, next to the subject of the open safehouse, and in the head of the Hotline and of the Briefing.
  Where that is too little, this gives way in turn: the question, which is not there at all where it has no room for some words, then "Leaves in 6 s" becomes "6 s", then how many more there are, then the tabs, and what I said is cut last.
  The time and "Undo" always stay, and so does the beginning of the first tab.
  *Assumed*: of my own words it has the first 60 characters, and an answer that I chose is there whole.
  *Assumed*: where a row of the Hotline or the Briefing itself says it already there is no line, since it would hide the answers to the next question.
  It tells of the last one that I gave, which is the one that `⌘Z` takes back, with how many more there are, and stays while an answer cannot leave, with why.
- **It leaves only while the daemon is heard, and only when it is known that its question still waits.**
  Until then it stays, and says why.
  *Assumed*: when HQ is more than two seconds late, the machine slept, and HQ waits for a word of the daemon first.
  It asks for that word at once, since a daemon that slept as well has nothing new to say.
- **When nobody knows whether its question waits, only I can say what becomes of it**, so the question counts as one that waits for me again.
  It has "Undo" and "Send all the same".
- **An answer whose question is over is not sent**, and a [toast](#toasts) says so with what I said.
  The question shows it too while it is on the list.
- **`⌘Z` takes back the last thing that I did, and pressed again the one before**: an answer, a question that I left for later, or a part of a question.
  An answer and a question for later are steps of [the one history of the window](#undo-and-redo), and a part is taken back only at its question.
  What did not leave yet comes before a question that I left for later, and before a part while the line at the top names it, so that the key takes back what the line names.
  "Undo" next to an answer takes back that answer, whatever I did after it.
  I am at its question again then, with what I wrote, whole: after "1, but not Friday" the field says just that, as a draft.
  Once the last one left it takes back nothing older that is not held still, and wherever I press Undo then, a [toast](#toasts) says "Too late, it has gone to the agent".
  From outside the two screens the key is for this until 5 seconds after an answer left.
- **After that it can be changed, and not taken back.**
  "Change" on the question in `Decided`, or `C`, opens it again, and what I say now is sent as a [second answer](questions.md#another-answer) that says which one it takes the place of.
  The answer that its agent has is marked among the others meanwhile.
  It is held for 8 seconds as the first was, and "Undo" brings back what I wrote.
  `esc` leaves the first as it was, and the same answer again sends nothing, unless it did not reach its agent.
  What I had typed before the question ended is there again then.
  A question that ended so long ago that the daemon does not have it any more is refused, which a [toast](#toasts) says.
  A question of several parts is answered anew as a whole.
- **`Decided` shows the answer that counts**, and at the question the first one below it, with a word when its agent was not told of the new one, or when no agent ran in its session to read it.
- **"Change" is there for as long as its agent can be told**: the session that asked runs, in a workspace, and I answered from here.
  What I am writing stays when that session ends, and the daemon refuses it then, which a [toast](#toasts) says with what I said.
  What I typed stays while I go elsewhere, until I send it or leave it with `esc`.
- *Assumed*: **"Change" is in `Decided` alone**, and not on the row of `Open` whose question ended while I was there.
  "Undo" from another place takes a change back without going to its question: the first answer counts, so nothing waits for me.
- **What cannot be turned round cannot be changed**: a release that I agreed to, or a command that I allowed.
- **Quitting HQ within the 8 seconds sends nothing**, and the question still waits.
- **An answer that could not be sent is sent again as it is**, because it may have arrived, and only while the daemon says that its question is open and has no answer.
  A question takes one answer, so the daemon that has it already says with what, and the same one counts as sent.
- **What I answered and nobody took waits for me again**, in the terminal of its agent, because [its hook is silent](questions.md#the-states).
  One that the daemon does not know my answer to, as after a restart, can be answered again.
- *Assumed*: **an answer that the daemon refuses puts its question back**, with what I said, and a [toast](#toasts) says why.

## Starting a workspace and a session

One dialog starts a workspace.
`N`, `⌘N` and every "+" of the list open it.

| Field | Holds | Starts on |
|---|---|---|
| Project | The [project](workspaces.md#project) and the [folder](workspaces.md#folders) in it, as [one path](#the-project-and-the-folder): `platform/0.19`, or `platform` for no folder. | The path of the heading or of the card I am on. |
| Runs on | [Placement](workspaces.md#placement): anywhere, or a machine, each with whether it answers. | This machine, while it is the only one. |
| Start from | One [input](#the-smart-input) for a name, a number, a branch or a link. | Empty, with the keys. |
| Base branch | The branch that a new one starts from. | *Assumed*: in a folder that begins with a version, `release/<version>` when the repositories have that branch, and otherwise the default branch. |
| First session | [Who starts in it](#the-first-session), and with what. | What the last workspace I made started with. The first time, Claude. |
| Advanced | The name of the workspace, and its branch, when I want others than komrade proposes. | Closed. |

- **Project, Runs on and Base branch are lists that I search by typing.**
- **It asks for no repository.**
  A new name takes the [default set](workspaces.md#the-default-set) of the project, and a pull request, an issue or a branch that exists starts in its own repository.
  Another one [joins later](workspaces.md#adding-a-repository), when the work turns out to touch it.
- **What I chose is remembered once I create**: the first session, the model and the first message of an agent, and the last command of a plain shell.
  A dialog that I close leaves nothing behind.
- **The dialog shows what it will make before I say so**: the address of the workspace, its branch, and in which repositories that is new.
  Under "From" it says what the base branch above does not: that a new one starts from my own branch, with commits that `origin` does not have, or from another branch in each repository.
  Otherwise there is no such line.
  The [workspaces](workspaces.md#what-it-starts-from) say what that is, and not the dialog, so the CLI and the picker can say the same.
- **`⌘⏎` creates it**, by exactly the name and the branch that the dialog showed.
  A second time is refused by the daemon and never makes another one.
  Pressed before the proposal is there, it is remembered, and carried out when the workspace and the branch are called exactly what I typed.
  Anything else is only shown, and typing on forgets it.
- **What the daemon could not answer is asked again by itself**, as soon as the daemon is heard again, and ever later while it still cannot, up to a minute.
  What it refused is not asked again.
  While it is not known which branch a new one starts from, the dialog says so and creates nothing.
- **A dialog that is opened while a project is still searched hears what the search found**: its folders and its repositories come without opening it again.
  It asks for them ever later while the search goes on, up to a minute.
  In an open list I stay at the line that I look at when others arrive above it, and Enter takes nothing when that line is gone.
  While nobody said which folders there are, it says so and offers none as new.
- **The dialog stays open until the daemon answers**, so what cannot be made is said in it, in the words of the daemon, and nothing I typed is lost.
  Then it closes, the card is selected as soon as the list has it, its heading is expanded, and its first session is in front, with the keys.
  When I typed in a session, in the search, in a note on the code or in another text field before the list had it, only its card comes, and the selection and the keys stay where I am.
- **`esc` closes it while it works, and the work goes on.**
  It takes minutes when a repository is cloned first.
  When something goes wrong after that, a [toast](#toasts) says it, and when all went well the card is there and the selection stays where I am.
- **What is done half stays, and the dialog says what is there.**
  When the workspace is made and its session did not start, the button starts the session again, and another one goes to the workspace.
  When the session runs and [its agent did not start](../architecture/agents.md#starting-an-agent), the session is there as a plain shell: the dialog says why, and how I start it there by hand, in the words that the CLI uses, and its button goes to that session.
  The daemon does both steps, so when it does not say how it went, neither is known, and the dialog says so.
  It stays at the name that it asked for, and proposes no other: when the workspace is there after all, that name is refused, and no second one is made.
  When it is not known whether its session started, only the workspace is offered: another try could make two.
- **Runs on names a machine only when I choose one.**
  It is drawn once there is a second machine, with [step F3](../plan.md#f3-machines-report-and-reconcile).
- **The keys**: `⇥` and `⇧⇥` go from field to field, `↑` and `↓` through the lines of a list or of what the input was read as, `⏎` chooses the line or opens the list, and `esc` closes the list, and then the dialog.
  In the list of [the first session](#the-first-session), `↑` and `↓` choose who starts, `→` goes to what it starts with, and `←` comes back.
- **Without a project there is nowhere to make a workspace**, so the dialog says what a project is, and the command that declares one, to copy.
  `N`, `⌘N` and the "+" above the list open it as always.
  The heading of a repository has no "+": it is no project.

### The project and the folder

They are one input, called Project, and it holds one path, as a [heading](#headings) does.
"Runs on" stands next to it.

- **Its list has every project under its factory, and below each project its folders**, each as its whole path: `platform`, `platform/0.19`, `platform/0.20`.
- **Choosing a project alone means no folder.**
- **I search it by typing**, over the paths, the factories and the names of the repositories.
- **A folder that is not there yet is offered under "New folder"** when I type it: `0.21` makes one in the project that is chosen, and `platform/0.21` one in `platform`.
  What may still become the name of a project or of a factory is offered as a folder only with its project in front.
- **The base branch follows the folder**, also a new one.
  A branch that no repository of the default set has is no base: the dialog then starts from the default branch.

### The smart input

The input is read as I type, and shows what it understood, three at most.
One question is with the daemon at a time, and an answer for a text that I typed on from is not shown.
A forge is asked for a number, a link or words of a title, once for each that I finished: when I typed nothing for 600 ms.
Its answer counts for a minute, so another name asks nothing again.
`↑` and `↓` choose another one.
An emptied input is a fresh start: what was proposed is forgotten, and so is the line that I chose.

| I type | It is | It makes |
|---|---|---|
| Nothing | — | A line that says what can be typed. |
| `partition metrics` | A name. | A workspace `partition-metrics` with a new branch of that name, in the default set of the project. |
| Words of something that is there | A name. Under it the workspaces, the pull requests, the issues and the branches that have every word. | What I choose of them. |
| `#1234`, `1234` or `gizmos#1234` | A pull request or an issue of a repository of the project. | See the next two. |
| A pull request | | A workspace named after its title, with **its branch checked out**, in its repository alone. The base cannot be chosen: it says what it goes into. |
| An issue | | A workspace named after its title, with a new branch `1234-<name>`. *Assumed*: in **the repository of the issue alone**. Another one [joins later](workspaces.md#adding-a-repository). |
| A branch that exists | A branch of a repository. | A workspace with that branch checked out, in its repository. |
| `fix/offset-overflow`, with no such branch | A new branch. | A workspace named after its last part, with that branch. |
| A link to a pull request or an issue on a forge | The same as its number. | The same. When its repository is one of another project, the dialog goes to that project. |

The cases in which it is something else:

| Case | The dialog says | I can |
|---|---|---|
| Two repositories of the project have the number | "Two repositories have #88. Which one?", with both. | Choose one. Until I do, nothing is created. |
| It has a workspace already | That it is in that workspace, by its address. | Open it: the button says "Open workspace", and nothing is made. |
| No pull request and no issue has the number | "No #9999 in gizmos or widgets". | Use the number as the name. |
| The forge does not answer, and komrade knows the number | What it knows, with as of when. | Go on. |
| It is a pull request from [a fork](../open-questions.md#pull-requests-from-forks) | Its title and how it stands, and that its branch is in another repository, which komrade does not check out. | Type a name or a branch. |
| The forge does not answer, and komrade does not | That it cannot be looked up, and that names and branches still work. | Use the number as the name. |
| GitHub is [switched off](changes.md#a-forge-that-is-switched-off) | What komrade knows of the number, with as of when, or that it is not known here. Nothing is asked, whatever I type. | "Ask once", which asks for this one and leaves GitHub off, and which `⏎` in the input does too. Or use the number as the name. |
| No project has the repository of a link | "No project has acme/gizmos". | Add the repository to a project first. |

- **Words of a title are looked for in what is known first**, at once: the workspaces, the open pull requests that komrade knows, and the branches.
  Once I stop typing the forge is asked too, for the open pull requests and issues of the repositories of the project.
  - The words may be in any order, in any case, and a part of a word counts.
    GitHub itself finds whole words alone, so a word that I am still typing finds only what is known.
  - Fewer than three characters are looked for in no title.
  - The forge is not asked any more when I empty the field, close the dialog or make the workspace before that.
  - The forge is not asked when two workspaces have the words, as the list is full then, and not for more words when it said everything it has for fewer.
  - What I see of a forge that is switched off or does not answer is what komrade knew, with as of when, and nothing else is said of it.
  - Its answer takes no line away that I went to with `↑` and `↓` or a click.
    The name stays the first line, so `⌘⏎` makes what I typed until I choose another one.
  - A pull request that is listed stands for its branch, which is no line of its own then, unless another repository has that branch too.
  - A workspace whose branch has the words is listed with the workspaces.
  - What cannot be started, as a pull request from a fork, comes last.
  - Words that give no name, as `panic:`, are looked for in titles all the same, and only what has them there is listed: workspaces, pull requests and issues.
    None of them is chosen until I choose it, so `⌘⏎` makes nothing and opens nothing then, and the dialog says below them why my words give no name.
    The same goes for whatever else is like words that the daemon refuses, as a branch that cannot be next to another one.
  - A pull request or an issue that has a workspace is not listed: the workspace is found by its own name and title, and the item by its number or its link.
  - One that I chose stays chosen when I set another name for its workspace.
- **A number is taken as the name only when I choose that line.**
  Until I do, nothing is created.
- **The title becomes the title of the workspace.**
- **A branch that the clone does not have is fetched first**, when I create the workspace, and the dialog says so before.
- **A name is made from a title**: its first words that say something, without the type in front, as `feat(fetch):`.
- **Nothing here needs the internet but a number or a link that komrade does not know, and the titles of issues.**

### The first session

| Choice | Is started with |
|---|---|
| An agent CLI: Claude today | Its model: its default, the largest or the fastest. Its first message. |
| Plain shell | A command that it runs first, if I want one, as if I typed it, so my `PATH` and my aliases apply. The shell stays when the command ends. |
| No session | Nothing: only the workspace is made. |

- **They are one list**: who can start at its left, and what the one that is chosen starts with at its right.
- **It names no agent CLI but Claude**, because komrade [supports no other](../plan.md#b1-hooks-and-status).
- *Assumed*: **the largest and the fastest model are the names that the agent CLI itself has for them**, so they do not go stale: `opus` and `haiku` for Claude.
  Its default is no name at all: the agent CLI takes what I configured there.
- *Assumed*: **an agent gets the text of the issue or the pull request as its first message**, and "Nothing" switches that off.
  The repository, the number and the title come before it, as `acme/widgets#34: fix(client): retry after a timeout`.
- **The text is read when I create, before anything is made**, with [`read-item-text`](../architecture/control-plane.md#the-operations-of-review), so it is what the forge has at that moment.
  That takes up to five seconds, and seven when the daemon itself is silent, in which the button says "Reading the pull request…" or "Reading the issue…", and then "Creating…".
  `esc` closes the dialog meanwhile, and the work goes on as it does later.
  For a plain shell, for no session and for "Nothing" it is not read.
- **An agent starts without the text when it cannot be read**, as when its forge is switched off or the daemon is older.
  It gets the line with the title alone, and once it started a [toast](#toasts) says why.
  When it is not known whether it started, what says so says this too.
  A toast also says when the agent got [the beginning of the text at most](../architecture/agents.md#starting-an-agent), and where the rest is.
- **The app keeps the text nowhere**: not in a file, and not in its log.
- *Assumed*: **when I start from my own words, those are the first message.**
  A name or a branch of one word says nothing to do, so the agent gets nothing and waits for my prompt, and the list says "only a name".
  `komrade workspace start --agent` does the same.
- **A command is one line.**
  The dialog refuses one with a line break or another control character in it, before it makes anything.
- **The command is not kept with the session**: one that is down starts again as a plain shell.
  A session that komrade knows a conversation of starts again with its agent, which [goes on with it](../architecture/agents.md#resuming).
- **A session in a workspace that is there needs no dialog**: the ["+" after its tabs](#the-tabs-of-a-workspace) starts it.

## The window as an image

`komrade_hq --screenshot <file>` draws the window into an image file and quits.
It is how the window is compared with the mockup, and one version of the window with the next.
It is built with the cargo feature `screenshot`, which is no part of the app that is installed, and `just hq-screenshot` runs it.

- **Nothing shows on the screen.**
  No window is opened: the app runs on the platform that gpui has for its tests, whose windows are values in memory.
  Nothing is shown, nothing takes the keys, and the Dock holds no icon, so it can run while I work, and from a script.
- **The image is what a window would show.**
  Two parts are the real ones: the text is shaped by the text system of the machine, and each frame is rendered through Metal, into a texture and never onto a display.
  The image has two pixels for each point, as on a Retina display.
- **It shows the state it is asked for.**
  `--fixtures` shows the inbox that the app holds itself, `--keys` presses keys before the window is drawn, `--size` sets its size in points, `--diff unified` or `--diff split` lays the diff out, and `--overview over` or `--overview place` opens the overview.
  Every other option is in `Args` of `komrade_hq/src/main.rs`, with its values: what the fixtures hold, what the terminals show, what is open, and what a daemon would have answered.
- **Without `--fixtures` it is drawn over my own daemon**, and does there what a window does.
  It waits two seconds for the inbox first.
  It attaches to the session in front, which gets the size that it has in the image, and `--keys` acts on my real workspaces and sessions.
  So a script or an agent always gives `--fixtures`.
- **The same state draws the same image**, pixel for pixel, so two images that differ show a change.

## Selection

The selection is the one card of the list that the window is about: a workspace, or a pull request with no workspace.
The main area shows it, and it is called the open workspace.
Next to it a [heading](#headings) can be selected, for what I do in the list alone.

- **Moving through the list selects.**
  `J` and `K`, or the arrows, go over the headings and the cards in the order of the list.
  On a card the rest of the window follows at once.
  On a heading it stays on the workspace that was open.
- **`⌘[` and `⌘]` go from workspace to workspace**, from anywhere, and pass over the headings.
- **A selection survives a change.**
  When the list changes under it, the selection stays on the same card.
  When that card leaves the list, the selection goes to the card that took its place.
  When I collapse the heading it is under, that workspace stays open, and `J` and `K` go on from the heading.
- **A selection that moves by itself marks nothing read.**
  The card it comes to is shown, and only a key or a click of mine on the list opens it, also one that selects the card it is on already.
  So the card that is selected when the app starts stays unread until I select it.
- **Changes opens on its files**, on the first file that is [new since my last look](reviewing.md#new-since-my-last-look).
  The files are there before it is known which are new.
  Until then the first file of the change is shown, and once it is known Changes goes to the first new one, but only when I did nothing in Changes since it opened: whoever reads or scrolls already stays where they are.
  A [setting](#settings) opens it on all files instead, or on [the overview](#the-overview), over the files that are new.
  It counts for the changes that I come to from then on, and what a toast shows me on the code opens on the code.

## Files

The [tree at the side](#the-files-at-the-side) lists files under their folders, and [Changes](#changes) shows the diff of the file I am at, or of every file.
I come to a file by choosing it in the tree, or by scrolling to it.

- **The folders nest**, each under the folder that holds it, as in an editor.
  A folder that holds one folder and no file is one row with it, as on a forge: `api/src` is one row while `api` holds nothing else, and two rows once it does.
  Within a folder, its folders and files are in the order the patch first names each.
  *Assumed*: in `Files`, which also has files that no patch names, folders come first and then files, each by name.
- **A folder collapses and expands** with a click on its row, and `⇧X` collapses the folder of the file I am at, or expands the collapsed folder that holds it.
  A collapsed folder stays as I left it while I look at other changes and when another repository joins the workspace, and is not kept when the app quits.
  The file I am at in a collapsed folder marks that folder.
- **The tree follows the file I am at**: scrolling through every file expands the folders that hold the file it comes to, and the tree scrolls it into sight.
  A folder row shows no mark: its files have theirs.
  What a file gains and loses is at its head in the code, and what the whole workspace does is above the tree.

- **A lockfile or a generated file starts collapsed**, as on a forge.
  A collapsed file shows its header, with what it gains and loses, and none of its lines.
  `X` shows its lines, and so does a click where they would be; `X` again hides them.
- **Any file can be collapsed**, with the same key.
  A file stays as I left it while I look at other files and other changes, when its change moves on, and when another repository joins the workspace.
  It is not kept when the app quits.
- **A tool wrote a file when its path says so.**
  The rule is data of `komrade_hq_change`, `GENERATED`: the name of a lockfile in any folder, such as `Cargo.lock`, `package-lock.json`, `yarn.lock`, `pnpm-lock.yaml` and `go.sum`, and the end of a name that a tool emits, such as `.min.js`, `.js.map` and `.pb.go`.
  A repository can say more with `linguist-generated` in its `.gitattributes`.
  The app reads no repository yet, so it goes by the path alone.
- **A long diff is drawn in one colour.**
  Reading code for the colours of its syntax takes longer the more code there is, and the window waits for it.
  The diff of one file is read up to 5000 lines, `HIGHLIGHTED_UP_TO_LINES`, and its head says so when it is longer.
- **A column of line numbers is as wide as the widest number of its file**, and no wider.
  A file that the change made has no column of old numbers, and one that it removed none of new numbers; in two columns, the side it has takes the row.
- **A line is never wrapped**, and nothing offers to wrap it.
  A line longer than the code is cut where the code ends, and the code scrolls sideways, with the trackpad or a wheel with shift, while the numbers stay where they are; in two columns both sides scroll together.
  It scrolls up to the end of the longest line: of the file, or of the change when it shows every file, both counted when the files arrive, so nothing is measured while I scroll.
  A tab goes to its next stop, every 4 letters, and it is copied as the tab that it is.
  A file alone opens at the start of its lines.
- **The code zooms**: `⌘+` and `⌘−` go through 70% to 200% of the size of the mockup, and `⌘0` goes back to it.
  The size is a [setting](#settings), kept in `hq.toml`; it zooms the code and its numbers, and nothing else of the window.
- **The code can be selected and copied**, as text in an editor.
  A drag selects from where I pressed to where I let go, shift and a click runs the selection on to there, a double click selects a word and a triple click a line.
  A click alone selects nothing, and [marks the line](#the-marked-line) for a stamp.
  `⌘C` copies it, and `⌘A` selects every line of the code: of the file, or of every file.
  A copy holds the code alone, its lines joined by a line break: no number, no sign and no header of a hunk.
  In two columns a selection stays on the side it started on, old or new, as on a forge, and `⌘A` selects the new side.
  Among every file a selection runs over as many files as I drag it over, and their heads and the notes of collapsed files add nothing.
  The selection is the state's: from a row and a column to another, so a row scrolled out of sight stays selected and is copied, and scrolling sideways or zooming keeps it.
  Anything that lays the code out another way ends it: another file alone, another layout, a file collapsed or expanded.
  A push does not, as long as its lines are still there: the selection goes along with them.
  *Assumed*: when they are other ones now it ends, and an open [ring](#the-ring) closes, so no stamp lands on code that I did not choose.
  It also ends when a file that it touches was [whole](#the-whole-of-a-file), as a push shows the diff of that again.
  It is drawn behind the code in the token `selected_code`.
  `--select 3:4..12:10`, or `old:3:4..12:10` in two columns, selects the code before the window is drawn into an image.
  `3:0..3:0` is a click, which [marks the line](#the-marked-line), and `--then-keys r c` presses keys after it.
  `--drag 600x20..1200x450` holds the mouse down at one point, moves it to another, and draws the window before it is let go.
- **The window does no more work than what I look at asks for.**
  What a change does to its files is worked out once, when the files arrive: the tree, and what each file and the whole change gain and lose.
  Collapsing or expanding a folder costs one step for each row in sight.
  Going to another file lays out the diff of that file and nothing else, and a collapsed file is not laid out at all.
  The file tree and the code draw the rows that are in sight.

### What is new and what I viewed

[Review says](reviewing.md#new-since-my-last-look) which files and lines are new since my last look, and which files I viewed.

- **`New` lists the new files alone, and `All` every one**, in the tree and in the code that shows every file.
  The switch is over the tree while it lists what changed, next to `6 of 14 viewed`, and in the palette. It has no key.
  Each workspace that I open starts with `New`.
- **A file with a [stamp](#stamps) or words of mine that were not sent is listed under `New` too**, so that nothing I still have to send is out of sight.
  That makes it no new one: it has no dot, and does not count in `2 of 3 new`.
  The number of its stamps in the tree says so when the mouse is on it: "A stamp that was not sent keeps it here".
- **The switch is there only when some files are new and others are not.**
  When all of them are, when none is, or while it is not known yet, every file is listed, and no line has an edge.
  Right over the tree it says that nothing is new since my last look, or that review lost what I saw.
  Files that left the change since are named there too: the first one, and how many more.
- *Assumed*: **the list goes from `All` to `New` by itself only while I did nothing in Changes since it opened.**
  A push lists every file while the two diffs are compared again, and so does a repository that joins the workspace.
  Once I did something every file stays listed then, and the new ones are one click away.
  Scrolling the code is something, also when Changes opened on `New`.
- **I am never moved off the file that I read.**
  When it is not new any more, by `R` or by a mark that is set elsewhere, I stay at it, and every file is listed.
- **Going to a file that is not new lists every file**, so what I choose is always there, also when I choose its stamp in [the list](#the-list-of-stamps).
- **A repository of which nothing is new says "Nothing new here"** in the place of its files, while another one of the workspace has new ones and `New` is listed.
- **A new line has a yellow edge**, also one that the change removes.
  The head of a new file says where I am among them, `2 of 3 new`.
- **`V` marks the file I am at as viewed**, and takes that back when it was.
  With code selected it is the letter of [voice](#voice), and marks nothing.
  The box at the head of a file does the same for that file.
  Two quick presses mark it and take that back, whether review answered in between or not.
- **In the tree a new file has a yellow dot, and a viewed one a check in the place of its sign** and no dot.
  A viewed file stays under `New` and keeps its lines, so that nothing moves under my hand.
- **`R` says that I have seen the change I am at**, at the head and against the base that are on the screen.
  In a workspace of several repositories it is about the one I am at, as `E` goes from one to the next.
  It does so also when nothing of it is new: what I saw last may be an earlier head.
- **`R` marks the change as read as well**, up to the same head, so its card says nothing of new commits that I have seen.
  A mark that is past that head already stays.
  When review does not set the seen mark, it is not asked for the read mark either.
  It is asked also when the change counts as read, because what HQ heard last may be from before an undo.
- **`R` only ever sets.**
  Pressed again it takes nothing back: [undo](#undo-and-redo) does, with both marks in one step.
- **A mark is shown once review says that it is there**, and a toast says why when it is not.

### Every file

The code shows the diff of one file, or of every file, one after the other in one scroll, as a forge shows a pull request.
`⌥A` goes from one to the other, and so does the line Files of [Display options](#display-options).
The choice is a [setting](#settings), kept in `hq.toml`.

- **Each file is under its own head**: its path, what it gains and loses, and what became of it.
  Where there is no room for the whole path its folders give way first, with "…" in front, and its name stays.
  The head of the file whose lines are at the top stays at the top while I scroll through them.
  A click on a head shows its lines or hides them.
  The head of the file I am at has a dot before it, and is brighter than the others.
- **A file that shows no lines says why** in one line under its head: it is collapsed, it is no text, or no line of it changed.
  A lockfile or a generated file starts collapsed here too, and `X` or a click shows its lines.
- **The code stays where I read it when a change moves on**, mine or that of another repository.
  The first line that I see under the head at the top stays where it is, or the nearest one when its file is another one now; when the file is gone, the next file of its change comes there.
  The files at the head before stay until the commits of the new one are there.
  One file alone stays in the same way, and at its start when I am there.
- **A click in the tree scrolls to the head of a file**, and the tree follows the file at the top as I scroll, or the last file once I am at the end.
  `X` shows or hides the lines of the file at the top, and the code scrolls to its head; a click on a head further down leaves the scroll where it is.
- **Unified and split both work**, and so does split when the code is wide enough.
- **It stays smooth on a pull request of 1,000 files and 100,000 changed lines.**
  When the files arrive, the rows that each file takes in one column and in two are counted, without laying anything out.
  The code is rows of one height: where each file starts is worked out from those counts, and finding the file of a row is a search over those starts.
  A file is laid out and coloured when a row of it comes in sight, and the code keeps the last 32 it coloured.
  Going to a file moves where I am and nothing else; a layout or a fold works out where each file starts again, which costs one step for each file and nothing for each line.
  The syntax of each file is read up to `HIGHLIGHTED_UP_TO_LINES` lines, as for one file.

### The whole of a file

A click on the header of a hunk, its `@@` row, shows [the whole file](changes.md#the-whole-of-one-file) in the place of its diff, and so does `W` for the file I am at.
The same key goes back to the diff.
While a line is marked or code is selected, `W` is [Why?](#the-keys-of-the-stamps), and the `@@` row still opens the file.
*Assumed*: the key, and what is marked so below.

- **The same line stays at the same height.**
  After a click that is the first line of that hunk, and after the key it is the first line in sight that the diff and the whole file both have.
- **What changed is marked among the other lines**, as in the diff: added and removed lines with their colours, and both numbers.
- **The whole file is one hunk**, so it has one `@@` row, at its top, and a click on that goes back too.
  The `@@` rows of a diff look as they did, and nothing offers to show a few lines more.
- **It works in one column and in two, for one file and among every file**, and the head of the file says "whole file".
- *Assumed*: **a selection within one hunk stays on its lines when a file opens.**
  One over several hunks ends, as lines that I never selected come between them, and each ends when the file closes: the diff may not have its lines.
- *Assumed*: **a collapsed file is expanded when I open it whole.**
- *Assumed*: **a file stays whole** while I look at other files and other workspaces, until its change has another head.
  Then it is its diff again, at the nearest line.
  Of the workspaces that I do not look at, the last 16 files that I opened keep their lines, and any other is read again when I come back.
- **A large file opens too, up to what review reads.**
  Only the rows in sight are drawn, and over `HIGHLIGHTED_UP_TO_LINES` lines it has one colour, which its head says.
- **When a file does not open, its diff stays and a [toast](#toasts) says why**: it is or was binary, too large, a symbolic link or a submodule, the head has no file there, review let go of the head, or the daemon is older than the app.
  A file that the change made or deleted is not asked for: its diff has every line, and the toast says that.
- **It is the head of the change**, so an edit that is not committed is not in it.

## Stamps

A [stamp](reviewing.md#stamps) says one of nine things about code with one key.
This section is how I set one in [Changes](#changes); what each says, and what the agent gets, is in [reviewing](reviewing.md#sending-stamps).

Tom chose the look of the ring on 2026-12-29, and named the letters `D`, `M`, `B`, `T`, `U` and `V`.
*Assumed*: `O`, `R`, `W`, `K` and `P`, which follow the same rule: a key says what it does.
The sizes and the times are those of the page he chose it from.

### What a stamp is on

- **With something selected, it is on exactly that**: a word, a part of a line, or lines.
  A double click selects a word, and a name with `_` in it is one word.
- **Otherwise it is on the line I click**, which is [marked](#the-marked-line) then.
  Pointing alone chooses nothing.
- **It can be on any line of the file**, also on one that only [the whole file](#the-whole-of-a-file) shows.
- **Blanks at the ends of a selection do not count**, and a selection of the whole text of a line is that line.
- **In one column a selection can hold old and new lines**, and the stamp is on both.
- *Assumed*: **a stamp is on one piece of one file.**
  When the selection runs over several files, or over several hunks, nothing is set and a [toast](#toasts) says so.
- *Assumed*: **the selection or the mark stays after a stamp**, so `R` and then `C` gives a name and a better one.

### The marked line

A click on a line of code, or on its numbers, marks that line with a thin frame.
*Assumed*: the look, and the rules below.

- **The mark is a selection with nothing in it.**
  There is one of the two at most, one function says what a stamp would be on, and the mark ends when [a selection ends](#files), and with `esc`.
  So `⌘C` copies nothing, and shift with a click selects from the character that I clicked.
- **A press on the code gives Changes the keys**, with either button.
- **A press that moves less than 4 points is a click**, so it does not select one character.
- **A click on a stamp selects what that stamp is on**: on the marked part of the line, its letter or its word.
  One on old and new lines marks its first line, and is changed from [the list](#the-list-of-stamps).
  `U` on a line where a stamp is on a part, or on more, takes off nothing, and a toast says so.
- **The word of a stamp comes after the code of its line.**
  Where the line is too long for the window the word stays in sight at the edge, until I scroll the code sideways.
- **A click that closes the ring or brings the window to the front marks nothing**, and one below the code ends what was there.
- **No key moves the mark.**
- **A stamp on a place that is out of sight brings it into sight.**

`C` opens a field for my words next to the code, under it or over it, and never on it, with the words that are there.

- *Assumed*: **`⏎` keeps them, `⇧⏎` starts a new line, and `esc` leaves them as they were.**
  Without any words left, the old ones go, and the stamp stays.
- **They are kept when I go elsewhere**, with a click or to another tab or file.
- **When komrade could not keep them, a toast says why and has a button that copies them**, also when a push changed the code under them, or the stamp there was sent, while I wrote.

### The keys of the stamps

| Key | Does | Way on the ring |
|---|---|---|
| `W` | Why? | Up |
| `T` | Test | Up and right |
| `K` | Keep | Right |
| `R` | Rename | Down and right |
| `B` | Bad | Down |
| `O` | Overdone | Down and left |
| `D` | Delete | Left |
| `M` | Move | Up and left |
| `P` | Prove it | None |
| `U` or `⌫` | Undo: takes the stamp off this place | None |
| `C` | Words of my own, with the stamp or without one | None |
| `V` | [Voice](#voice) | None |

- *Assumed*: **these letters are the stamps' only while Changes has the keys, and a line is marked, code is selected or the ring is open.**
  At any other time each letter does what [the table of keys](#the-keys) says, and so does every other key.
- *Assumed*: **`V` needs a selection or the ring.**
  With a marked line alone it keeps its meaning in the table, so no slip turns the microphone on.
- **The change says in its view that the letters are its own now**, and `komrade_hq` asks it first.
  So no feature learns of another.
- **A letter right after `G` belongs to `G`**, so `G` `W` and `G` `B` go where they always go.
- **They are for Changes alone.**
  The code on [the Hotline and in the Briefing](#the-hotline-and-the-briefing) takes no stamps, so their keys stay theirs.
- **`U` takes off the stamp that is there now, and `⌘Z` takes back the last step**, so it brings back a stamp that another one replaced.
- *Assumed*: **on a stamp that was sent, `U` and `⌫` resolve it**, whatever its agent did.
  On one that is [on its way](reviewing.md#stamps) no key does anything, and a toast says why.

### The ring

The ring opens on the code with the right button, for now: [a key for it](../open-questions.md#a-key-for-the-ring) is open.
With a marked line or a selection the letters work without it.
It is one thin band with eight icons and their keys, and the word is there only for the one I go to.

- **I hold, move towards a stamp, and let go.**
  Only the way I go counts, and not how far.
- **It is drawn after 0.17 seconds.**
  When I let go before that, the stamp is set and no ring was seen.
- **A letter works as soon as the button is down**, also before the ring is drawn.
- **Back in the middle, letting go sets nothing.**
- **A short press leaves it open**, for a click or a letter.
  *Assumed*: a press is short when I let go in the middle before the ring is drawn, and the ring is there at once then.
  `esc`, a click beside it and scrolling close it.
- *Assumed*: **left open, the mouse chooses what it is on**, the band or the row, and a click in the open middle closes the ring.
- **Each stamp always lies in the same place.**
- *Assumed*: **pressed on the selection, it is about that.**
  Pressed anywhere else on the code, it does first what [a click there](#the-marked-line) does, and is about that.
- **Any other key closes it**, and does nothing else.
- **Closing it with nothing chosen changes nothing**: what the press selected or marked stays.
- **It opens in 0.1 seconds and is gone in less**, and with "Reduce motion" of macOS nothing moves.

| Part | Size, in points |
|---|---|
| The band | From 46 to 84 from the middle, in the colour `overlay` with a thin edge |
| An icon and its key | 15, and the letter under it in 10 |
| The word of the chosen one | 24 high with corners of 7, its near end at 94 from the middle |
| The circle where I pressed | 15 from the middle, with a bit of it lit on the side I go to |
| A way counts from | 14 from where I pressed |
| `P`, `U`, `C` and `V` | A row of four under the ring and as wide as it, each an icon and its key, 26 high with corners of 8, the middle of the row at 133 below |

- **The chosen one has the colour of what it asks**: `orange` for a change, `blue` for an answer, as Why? and Prove it do, and `green` for Keep.
- **It covers little of the code**: the middle is open, and the band covers about 15,500 square points.
  Its word and the row under it come on top of that.
- *Assumed*: **`P`, `U`, `C` and `V` are no way on the ring**, so a long move down is still Bad.
  What I point at there has its colour, as on the band.
  They are for a click or their key, and the word of one is there only while I point at it, between the ring and the row.
- **Until [voice](#voice) is built, `V` is faint in the row**, and a click on it or its key says in a toast that voice is not there yet.
  With code selected the key says so without the ring too.
- **At an edge of the window the ring moves in**, until all of it is 8 points from the edge.
  The way still counts from where I pressed, so left is still Delete.
  The circle stays there too, and is drawn only while it lies whole in the hole of the band.
  *Assumed*: there is always room for the widest word, so the ring does not move while I choose.
- **The right button on the letter or the word of a stamp** is about what that stamp is on, as a click there.
  When the code does not show all of that, no ring opens, and a toast says why.
- **The ring closes when something else comes to the front**: the palette, another place or tab, or another window.
  When the letting go of the button was lost, as another app came to the front, it closes too, and sets nothing.
- **In a window that is behind another one the right button opens nothing**, and marks nothing.
- **`--ring 600x300..660x300` draws the window with it into an image**: the button goes down at the first point and is held at the second.
  `--ring-left-open` lets go at the first point, and points at the second.
  Both come after `--select`.

### Stamps on the code

- **A stamp on a part of a line has a mark under that part**, in its colour, and its line has none.
- **A stamp on lines has a bar at the numbers**, with its letter in a square at the first line.
  The square is where that line has no number, or in the place of its number.
  Of several stamps on the same lines, one that was not sent has both, and otherwise one that an agent answered.
- *Assumed*: **the colour says what it asks for**: orange for a change, blue for an answer, green for Keep, and the accent for words alone, whose letter is `C`.
- **The word of each stamp is at the end of its line**, with the part it is on and my words.
  Where there is no room for all of my words, they end with "…".
  In a long line that can be out of sight; the mark is not, and the list has them all.
- **A [click on a stamp](#the-marked-line) chooses it**, the smallest one when one is inside another.
- **A stamp that was sent is fainter**, and one that is resolved is in [the list](#the-list-of-stamps) alone.
  One that [an agent answered](#an-answer-under-its-line) is bright again.
- **A stamp moves along when the code changes**: see [where a thread sits](reviewing.md#where-a-thread-sits).
  One that lost its place is in the list alone, with the old text crossed out.
- **A stamp on a line that the diff does not have** is seen in the whole file, and its row in the list opens that.

### An answer under its line

A stamp whose [thread waits for me](reviewing.md#threads) is as bright as one that was not sent, and has the word "answered" with an arrow after my words.
The code stays what I read: no answer opens by itself.
I cannot reply in HQ yet.
Until I can, only resolving the stamp clears "answered" and takes it out of the number on the card.

- **`⏎` on the line opens what was said, and so does a click on "answered".**
  A click on that word again closes it, and so does `esc`.
  *Assumed*: when I marked another line since, `esc` ends that mark first.
- *Assumed*: **with several answers on one line, `⏎` opens the one on exactly what I chose, then the smaller ones first**, and goes round.
  On a line without an answer it is no key of the stamps.
  The palette has it too, as "Read the answer to the stamp", without naming the key.
- *Assumed*: **one is open at a time**, and opening another closes it.
- **It is under the last line of its stamp that the code shows, and the code goes on below it.**
  It takes room of its own and lies over no code.
  In two columns its words are on the side that the stamp is on.
  When it opens, it comes into sight with its line, and what I look at stays where it is when one above it opens or closes.
- **It has all that was said, the first thing first**, each with who said it and when.
  *Assumed*: an agent has the name of its workspace while it is the only one there, and otherwise the name of its session, and is "An agent" when that session is not known.
  Its Markdown is drawn as that of [a question](#the-briefing), which leaves out nothing that was written, and a link opens its page.
- **A word that comes while it is open is added to it.**
- **It closes when its stamp is resolved**, or when I go to another workspace.
  While the code does not show its line it is out of sight, and it is there again with the line.
- *Assumed*: **a stamp to which I had the last word stays faint and has no "answered"**, and `⏎` still opens what was said.
  While my reply was not sent, or is on its way, the answer and the row in the list say that.
- *Assumed*: **the card of a workspace says how many wait for me**, as "2 answered" before its dot.
  They make nothing unread, so they give it no dot.

### The list of stamps

A button in the head of Changes has the number of stamps that were not sent, and opens the list.
It says how many are on their way, and how many [an agent answered](#an-answer-under-its-line), too.
It is there once something is in the list, and the palette opens that too.
It holds those that were not sent, and those that are on their way or with the agent, each under its change and in the order of the code.
*Assumed*: those that are resolved are under one folded line at its end, "Resolved", each with who did it, until the next review is finished.
`⌫` or a click on "Open again" there makes [a new stamp of one](reviewing.md#what-an-agent-does-with-stamps), which takes the place of one that was not sent there, and `⌘Z` takes that back.
On a pull request the code on my screen changes with the push, so a stamp can be resolved before I see what was done.

- **A row names the stamp, the part it is on, my words and the place**, and how it stands.
  Of several lines it has the first one.
  When the text is another one now, or gone, the old one is crossed out.
  When the diff is too large to show, it says that in place of the lines.
  The number of the stamp is at the end of the line with the place, as `#4`.
- **A row that an agent answered says "answered"**, and going to its code opens the answer there.
  *Assumed*: when the code has no line for it any more, the answer is on the row, and whole on the row I am at.
- **It has the keys while it is open**, as a menu has: `↑` and `↓` go through it, `⏎` or a click goes to the code of the row and selects it, `⌫` takes the stamp off, or resolves it once it was sent, `C` changes my words, and `esc` closes it.
  A click next to it closes it too, and so does going to another row of the inbox.
  A key with `⌘` does what it does elsewhere.
- **`⌫`, `C` and `⏎` are about the row that I saw.**
  When it goes just then, or an agent resolves it, the first of them does nothing.
- **My words are never lost with their row**: when it goes while I write them, or can no longer change, the field closes and a toast has "Copy my words".
- **What I go on typing after a push closed the field is no command**, in the list and on the code, until I press an arrow or `esc`, or click.
  On the code the arrow or `esc` does nothing else.
  A toast says so for as long as that lasts, also when I had typed nothing yet, and taking it away gives the keys back too.
  A field that closes because I went to another tab, another row or a place says nothing, and the keys are commands at once.
- **A field on the code stays when the code gets another width**, unless what it is on has no place in the new layout.
  Then my words are kept, and the keys are commands at once: that was my own doing.
- *Assumed*: **going to the code closes the list.**
  When the diff does not have that code, the whole file opens.
- *Assumed*: **my words of a stamp that was sent do not change**, and a toast says so.
- *Assumed*: **the letters of the stamps do nothing in it**, but for `U`, which does what `⌫` does, and `C`.
- **The right button opens [the ring](#the-ring) on a row**, and that changes its stamp.
  A way or a letter of it does what it does on the code, to the stamp of that row alone, and the list stays open.
  The ring closes when the row goes, or when its stamp is sent.
- **A row that was sent, or is on its way, has no ring**, as its stamp does not change: `U` takes it off and "Open again" is on the row.
- **`⇧T` sends [all that were not sent](reviewing.md#sending-stamps)** in the open workspace, from the list and from Changes, and so does the button "Send" in the list.
  They [wake an agent that is idle](walkie-talkie.md#who-is-woken).
  The list and `⇧T` are there also while the diff is [too large](../architecture/control-plane.md#the-live-state-of-a-change) to show.
  Caps lock does not count as `⇧`.
  When nothing can be sent, a toast says why, and when no agent reads them now, another one says that, as for [mail](#answering-in-a-safehouse).
  When [one message had no room for all](reviewing.md#sending-stamps), a toast says how many wait for the next `⇧T`.
  It goes [after ten seconds](#toasts), as every warning, or once those went.
- *Assumed*: **they go to the workspace unless I pick a session of it in the list**, next to "Send".
  That counts for its workspace, also while I look at another one, until the session is gone or the app quits.
- **One whose file cannot be read [holds up its change](reviewing.md#sending-stamps)**, and a toast says so.
  Its button "Show it" goes to that change and opens the list at the stamp, where `⌫` takes it off.
  The list never opens by itself, as I may be typing somewhere else by then.
- **When it is not known whether they went, the toast says that**, and that `⇧T` goes on with it.
  It goes once another window found out, and when nothing is left to send.
  It names the branch when that is not the only change I see.
- *Assumed*: **a file in the tree says how many of its stamps were not sent.**
- **Sending is [not undone](#undo-and-redo).**

### Finishing a review

`⇧R` opens a strip under the code, and so does "Review" in the head of Changes.
In it I finish a [review](reviewing.md#reviews) of the change that I am at: a verdict, a few words if I like, and what I wrote on the code.
`R` stays what it is, [seen in one press](#what-is-new-and-what-i-viewed).

- **The strip takes the last lines of the pane**, and the code above it stays in sight and scrolls.
- **`A`, `R` and `C` choose the verdict**: approve, request changes and comment.
  Then the cursor is in the text, and `⏎` finishes, there and back at the verdicts.
  So an approval is `⇧R` `A` `⏎`.
  The other two need words, or something that I wrote on the code since the last review, and the strip says that until there are words.
- **`esc` goes back from the text to the verdicts, and closes the strip from there.**
  My words are there when it opens again, and the verdict is not.
  *Assumed*: they are kept for each change until the app quits.
- *Assumed*: **the three letters are the verdicts also with a marked line or a selection.**
  Every other key does what it does without the strip, but for `⏎`, which does nothing before I chose.
- **It says how many of my stamps go along, and to whom**, as [`⇧T`](#the-list-of-stamps) sends them.
  They go once the review is kept, and only those of this change.
  What I stamp after `⏎` is of the next review and does not go with them.
  While review has not answered my last stamp, it says that the number is not known yet.
  When no workspace has the change it says that they stay, and Keep by itself does not go.
- **My verdict and my words are sent to nobody yet**, and the strip says so.
  They are kept with the review, and [can be read as text](reviewing.md#reviews).
- **It says when I reviewed the change before**, and that the new verdict takes the place of that one.
- **The code stays as I read it while the strip is open**, and the review is about that.
  When commits come meanwhile, it says how many, as far as that is known, and "Show them" brings the new code and keeps my words.
  Otherwise that comes when the strip closes.
  When its files cannot be read any more, it says why, and not that the change moved on.
- **While the review is on its way the strip says so**, and nothing in it changes any more.
  It closes once the review is kept.
- **When the review was not kept, the strip says why**, and I can finish again.
  A toast says it when I closed the strip meanwhile.
- *Assumed*: **when nobody answered, `⏎` asks once more for the same**: the same verdict, words and commits, so that no second review is made.
  Until there is an answer they do not change, and the strip names the commit, as newer code may be on the screen by then.
- *Assumed*: **the strip closes when the code is no longer in front**: another tab, another row or [the overview](#the-overview).
- *Assumed*: **without code on the screen there is nothing to review**, as when the diff is too large to show.
- **Finishing is [not undone](#undo-and-redo).**

### Voice

`V` listens, and what I say becomes my words on the place, in a box next to it.

- **`V` again keeps them, and `esc` throws them away.**
- **While it listens, the letters of the stamps take or change the stamp**, which stays when I throw the words away.
  Any other key does nothing, but for one that leaves Changes.
- **It ends when Changes or the window loses the keys**, and the words are thrown away, as with `esc`.
  So the microphone is never on out of sight.
- **It hears English**, which is what I speak to agents.
- *Assumed*: **nothing leaves the Mac.**
  It is macOS's own dictation on the device, `DictationTranscriber`, from macOS 26, and HQ keeps no sound.

It has to be tried before anything is built on it:

1. **The microphone.**
   macOS ends an app that listens without saying what for, and `komrade_hq` is a plain binary that is not signed and has nowhere to say it.
   Find out what it needs, and whether macOS asks again after each update.
2. **How well it hears me**: English, with names of code in it.
3. **How soon the first word is there**, and what it takes in memory.

## The session of a change

A card has a line for each session of its workspace.

- **A session runs in HQ.**
  `T` goes to its [tab](#the-tabs-of-a-workspace), and a click on its line goes to the tab of that one.
- **A session that runs without a tab gets one again so**, whether I closed it or it was started from a shell, in a workspace and in a worktree that nobody adopted.
- **"Open in my terminal" shows it there**, from the palette and from the menu of a session.
  The app asks the [sessions](../architecture/control-plane.md#sessions) of the daemon to open it, and the daemon opens it as `komrade session open` does: the terminal that shows tmux switches to it, and `[terminal] focus` of my config brings that terminal to the front.
  A session whose tmux session is gone is started again in its worktree first.
- **A card without a session opens nothing.**
- **Opening is not undone**: it changes nothing that the app holds.

## Panels

A panel is a part of the window that can be shown or hidden.
Each one toggles with a key.

| Panel | Key |
|---|---|
| The list | `\` |
| The files | `⌥F` |
| [Overview](#the-overview) | `I` |

- **A setting decides the default, a key overrides it on the spot.**
- **The overview is a part of Changes, and remembers where I was.**
  `I` slides it over the code, and `I` again drops back into the diff at the same line.

## The overview

What the forge says of a pull request in full, and where the change stands in its stack.
Where it opens, over the code or in place of it, is a [setting](#settings), and what is in it is the same.

- **`I` opens it, and `I`, `esc` or a click next to it goes back to the code**, at the same line and with the same selection.
  In a pane that is no wider than the overview it covers the code whole, and the two keys go back.
  A file that I choose at the side comes in its place too, and so does what a toast shows me on the code.
- **`⏎` or a click on another change of its stack goes to that one, with its overview open.**
  `esc` goes back to the overview I came from, where I was in it, and from the first one to the code.
  `I` goes to the code of the change I am at.
  A change that has no row in the list is not gone to, and a toast says so.
- **A row opens on its files**, so the overview closes when I go to another one in any other way.
  With the setting that opens a change on the overview it is open there as well, and the keys stay where they are.
  A row that is known to have no pull request as it opens still opens on its files.
  When that is not known yet the overview opens, and stays: nothing jumps after.
  It stays open while the row I am at has other changes by itself.
- **Nothing under it counts as seen.**
  Another repository of the row whose code it covers is read once I am back at the code.
  What I do in the overview, opening and closing it too, is nothing that I did among the files: they still go to the first new one once that is known.
- **A press on it gives Changes the keys**, as a press on anything that is drawn in a pane does for that pane.
- **It has the keys while it is open.**
  What is about the code, such as `W`, `V` or the letter of a stamp, does nothing until I am back at it.
  Words that I was writing on the code are kept as it opens.
- **Over the code it is one column**: the stack, the checks, the description and what happened.
  The left side of the code stays in sight, dimmed, where the pane has room for it.
- **In place of the code it is a page of two columns**: the description and what happened at the left, and the checks and the stack beside them.
  In a pane of less than 720 points the checks and the stack are under them, and the head says how the checks stand: `2 failed of 8`.
  A branch with no pull request and no stack has one column.
- **Code in a text is never broken**: it scrolls sideways, and fades at the side that it goes on to.
- **Only the rows in sight are drawn.**
  An entry of the timeline shows the first 60 blocks of its text, and says that there is more on the forge.
- **"Ask again" stands next to why the forge does not answer**, and does what `⌘R` does.
  While the forge is asked and there is something of it already, the head says "asking again".
  When GitHub is asked nothing, a toast says why: it is switched off, it asks to wait, or the daemon does not read it.
- **The text I read never jumps.**
  What comes or goes above it by itself, such as a comment or a check that ends, leaves what is in sight where it is.
  Only where I go is brought in sight.
- **`⏎` and a click on a check or a link open the browser**, and so does `⏎` on what somebody did.

- **Its stack is listed from the trunk up**, each change with its number, its title and how its checks stand, and "you are here" at this one, or "here" on the page.
  A branch with no pull request has its name there.
- **It is there at once when it was read before**, and says when that was: "read 5 minutes ago".
- **What the forge said last stays while it does not answer**, with why over it, and the signs of the checks are faded.
  When there is nothing of it, the overview says why: no forge knows a pull request, the forge is asked, or it does not show it.
- **What failed comes first**, then what still runs, each on a line that opens its page.
  What passed is one line that counts it, and `⏎` or a click on that lists it.
- **The numbers are those of the checks that it lists.**
  The mark on a card is the forge's own count, in which [an older run](changes.md#known-content) may be.
- **Checks of another commit say so**: when the forge read them at another head than the pull request has now.
- **The timeline has the newest first**, in the order of the forge the other way round.
  Commits of one person with nothing between them are one line, with their number and the last of them.
  Under all of them stands who opened it.
  What I did says "you" where the pull request is mine, since only that says what the forge calls me.
- **A text of the forge is only text.**
  It is Markdown with its lists, code, tables, quotes and links.
  A line of code is never broken: what is wider than its room scrolls sideways.
  Nothing in it is loaded: an image is a link to it, also one that was pasted as HTML, with the words that it has: "picture: the new list".
  HTML leaves the text that it stands around, and its comments are not shown.
  A table with more than 32 columns has the words of the others in its last one.
- **No text holds up the window**, whoever wrote it: it is read when it is first drawn, and that takes longer with its length alone.
- **A link goes to a page of the web alone**, and the mouse on it says to which.
  A number, such as `#107`, is a link to that number on the forge.
- **`↑` and `↓` go through it** and stop at its ends: the stack, the checks, the description and what happened.
  `⏎` opens the page of what I am at, and goes to a change of the stack.
  `S` goes to the stack, and opens the overview there when it is closed.
- **Each change remembers where I was in it.**
  When the forge says more I stay at what I was at, and when that is gone, at what stands in its place.
  After a push I stay at the check of the same name, and when that passed, at the line that counts what passed.

## Focus mode

Focus mode gives the main area the whole width.
`F` hides the list and the files, and the diff becomes split when it is wide enough.

- **The list still works while it is hidden**: `J` and `K` move through it.
- **`F` again brings back what was open before.**

## Command palette

The command palette opens over everything, with `⌘K`, also from a session.
It is one search field over everything there is.
While nothing is typed, the workspaces I [opened last](#aggregates) come first, three at most and without the open one, and then all of it in this order:

| Kind | Entries |
|---|---|
| **Commands** | Everything that can be done now, each with its key. Later: approve, request changes, send the review to its session, and merge it. |
| **Workspaces** | Every workspace, by its name and its address. |
| **Sessions** | Every session, with the icon of its agent, its workspace and its status in a word. |
| **Pull requests** | Every pull request that is known, with its repository, its number and its checks. |

- **It searches by words in any order**, like the list, over what an entry says and what it is about: a workspace is found by its branch, too.
- **`↑` and `↓` stop at its ends**, and a search starts at the first line again.
- **Choosing a workspace, a session or a pull request goes there**: its heading is expanded, its card is selected, and its tab is in front.
  What keeps its card out of the list gives way, as little as it takes: a search ends, the list goes back to `Workspaces`, and "Show" to everything.
- **Every command shows its key**, so the palette teaches the keymap.
  A command without a key, such as [Display options](#display-options), is there too.
- **A command that cannot be done now is not offered.**
- **What I want often comes first among the commands**: `Inbox`, my terminal, refresh, Display options, the files, and split or unified.
- **A command that only moves me, or folds what is around me, is listed once I type**: next and previous, collapse and expand, the search of the list.
  Those take a key, and `?` has them.
- **A command has an icon only when one says what it does.**
- **No key reaches what is behind it, `⇥` neither**, and the same goes for the list of every key.
- **`esc`, or `⌘K` again, closes it** and gives the keys back to where they were.
- *Assumed*: **the workspaces I opened last are first only while nothing is typed**, so `⌘K` `⏎` goes back to the one before.
  They take the place of a list of the recently opened ones on top of the sidebar.
- *Assumed*: **a workspace counts as opened when it is on the screen for two seconds**, and at once when I chose it in the palette, so one that I pass with `J` does not count.
- **[Display options](#display-options) open in it too**, one line for each, with its value.
  `⏎` goes to the next value, and the palette stays open.
- **The worktrees that nobody adopted open in it too**, [alone](#worktrees-that-are-not-adopted), and so do [the files](#a-file-by-its-name).
- **A page with nothing left in it closes**, as the one of those worktrees does when the last one goes.

## Keymap

Every action of the app is a named command, and a key is bound to a command.
A click, a key and an entry of the palette all run the same command.
The bindings are fixed in the first version.

### Who gets the keys

| The keys are in | What a key does | It is seen by |
|---|---|---|
| The list | A key is a command. | The accent on the border of the selected card or heading. |
| The main area, on Changes or with no tab | A key is a command. | The accent as a line under the tabs of the pane. |
| The same, with a [marked line](#the-marked-line) or a selection | The [letters of the stamps](#the-keys-of-the-stamps) are the stamps', and every other key is a command. | The mark or the selection. |
| The main area, on a session | Every key without `⌘` is typed into the session, `⌃` and `⌥` among them. The keys with `⌘` are HQ's. | The same line, and the filled cursor of the terminal. |
| The ring | The letters of the stamps, and `esc`. | It is in front. |
| A text field, a menu, the palette or the dialog | It has them until it closes. `esc` closes it. | It is in front. |

- **`⇧⏎` starts a new line in an agent, with nothing to set in tmux.**
  HQ writes it as `ESC CR`, the one form that tmux hands on whatever its `extended-keys` says.
  The cost: that is also what `⌥⏎` is, so no program in a session can tell the two apart.
- *Assumed*: **`⌥` with a character types what the keyboard has there**, so `⌥` is no Meta key.
  `esc` and then the key is, in a program that waits for a key after `esc`.
- **`⌘L` leaves a session**, and gives the keys to the list.
  `T`, `⏎` or a click goes into one.
- **A key that brought me into a session types nothing there while I still hold it.**
- **Nothing takes the keys by itself.**
  A session that starts to wait for me is seen in the list, and the keys stay where they are.
- **A heading is selected only while the list has the keys.**
  When they go to the main area, the selection is on the card of the open workspace again.

### The keys

*Assumed*: this table.
`?` shows it in the app.

| Key | Command |
|---|---|
| `⌘K` | Command palette |
| `/` | Search the list |
| `J` `↓` / `K` `↑` | Next and previous in the list, headings and cards alike |
| `⌘]` / `⌘[` | Next and previous workspace, also from a session |
| `⏎` | On a card, go into the open workspace. On a heading, collapse or expand it |
| `esc` | While Changes has the keys: go back from the overview, to the one I came from through its stack or to the code, throw away what I say, close the ring, or end the selection of code or the mark of a line. Otherwise end the search. The first of these that is there, and without one, dismiss the newest toast |
| Space | On a heading, collapse or expand it |
| `←` | On a heading, collapse it. On a card, go to its heading |
| `→` | On a heading, expand it |
| `T` | Go to the session of the open workspace |
| `⌘L` | Leave the session, to the list |
| `G` `I` | `Inbox`, and back |
| `N` | New workspace: in the project and the folder of the selected heading or card, and from Changes in those of the open workspace |
| `⌘N` | New workspace in the project and the folder of the open workspace, from anywhere |
| `⌘T` | New session, or a tab for one that runs |
| `⌘P` | [Go to a file](#a-file-by-its-name), also from a session |
| `U` | [The worktrees that are not adopted](#worktrees-that-are-not-adopted) |
| `⌘R` | [Refresh](#connection): ask review to ask its forges now |
| `⌘1` … `⌘9` | A tab of the pane |
| `⇧⌘]` / `⇧⌘[` | Next and previous tab |
| `⌘W` | Close the tab, which [ends a session](#the-tabs-of-a-workspace) that komrade started |
| `⌘D` | A new shell in a pane on the right |
| `⇧⌘` and an arrow | Move the tab that way, into a new pane when there is none |
| `⌥⌘` and an arrow | Go to the pane that way |
| `⇧⌘D` | Open Changes |
| `E` | Next repository in Changes |
| `X` | Collapse or expand the file I am at |
| `⇧X` | Collapse or expand its folder |
| `W` | [The whole of the file](#the-whole-of-a-file) I am at, or its diff |
| `⌥A` | One file or every file |
| `⌥F` | Hide or show the files |
| `I` | Hide or show [the overview](#the-overview) |
| `S` | Go to the stack, in the overview |
| `V` | [Mark the file I am at as viewed](#what-is-new-and-what-i-viewed), or take that back |
| `R` | [I have seen this](#what-is-new-and-what-i-viewed): set the seen mark and the read mark |
| `⇧R` | [Finish the review](#finishing-a-review) |
| `\` | Hide or show the list |
| `⌘+` / `⌘−` / `⌘0` | Larger, smaller and actual size, of the tab I am in |
| `⌘C` / `⌘A` | Copy the selection, select all of the tab |
| `⌘V` | Paste into the session |
| `?` | Every key |

- **`N` and `P` do not go to the next and the previous file any more.**
  I choose a file in the tree, or scroll to it.
  `P` is free there, and asks for an explanation on [the Hotline and in the Briefing](#the-keys-that-answer).
- **A key is the character that it types**, wherever a keyboard has it: `\` is behind `⌥` on a French and a German one, and so are `⌘[` and `⌘]`.
  A digit with `⌘` is the key at its place in the row of digits, also where that row types the digits with `⇧`.
- **A key that I hold goes on only when its command goes one further**, as `J`, `⌘]` and `↓` do.
  `↵` never does, wherever the keys are.
  Any other command runs once, and the key does nothing more until I press it again.
- *Assumed*: **`G` waits a little more than a second for the letter after it.**
- **`T` does not open my terminal.**
  "Open in my terminal" is a command of the palette and of the [menu of a session](#the-tabs-of-a-workspace), and has no key.
- **"Show the terminal again" is a command of the palette without a key**, for a [terminal that ended](#terminal-panes).
- **A key comes with what it is about.**
- **`⇧⌘` and an arrow select text in a text field**, and move no tab there.
- **`⌘C`, `⌘A`, `⌘+`, `⌘−` and `⌘0` are about the tab I am at**, the code or the terminal.
  The keys of the code alone, such as `X`, work while Changes is in sight in any pane and the keys are not in a session.
  `?` and the palette list only what the app can do.

These come with what they are about, and are not on the main screen yet:

| Key | Command |
|---|---|
| `F` | [Focus mode](#focus-mode) |
| The right button on the code | [The ring](#the-ring) of the stamps |
| `W` `T` `K` `R` `B` `O` `D` `M` `P` | [A stamp](#the-keys-of-the-stamps), with a marked line, a selection or the ring |
| `U` or `⌫` | Take the stamp off this place, with a marked line, a selection or the ring |
| `V` | [Voice](#voice), with a selection or the ring. Otherwise the file is viewed, as above |
| `C` | Words of my own, with a marked line, a selection or the ring |
| `A` / `R` / `C` | Approve, request changes and comment, in [the strip of a review](#finishing-a-review) |
| `⇧T` | Send the [stamps](#the-list-of-stamps) and the comments that were not sent |
| `⌘Z` / `⇧⌘Z` | [Undo and redo](#undo-and-redo) |
| `M` | Write a message |
| `G` `H` / `G` `B` | [The Hotline and the Briefing](#the-hotline-and-the-briefing), and back. Both have [keys of their own](#the-keys-that-answer) |

Seven letters mean something else with a marked line, a selection or the ring, `V` only with the last two:

| Key | Then | Otherwise |
|---|---|---|
| `W` | Why? | The whole of the file |
| `K` | Keep | The previous card |
| `T` | Test | The session of the workspace |
| `U` | Undo | The worktrees that are not adopted |
| `R` | Rename | I have seen this |
| `V` | Voice | The file is viewed |
| `M` | Move | Write a message |

- **A click is enough for this**, so a letter that I meant for the window can set a stamp.
  It is seen on the line, `U` takes it off, and nothing goes to an agent before `⇧T`.
- **`esc` gives the letters back**, and the palette has each of these commands at any time.
- **`J` has lost its partner there**: `J` goes to the next card and `K` is Keep.
  `↑` and `↓` go both ways.
- **`⌘1` … `⌘9` still go to a session** while `T` is Test.

### One window

- **The app has one window for each daemon.**
  Starting it while it is open brings that window to the front and starts nothing, with `komrade hq` and with `komrade_hq` itself, and a line says so.
  Of two starts at the same moment, one opens the window and the other brings it to the front.
- **An app for another daemon has a window of its own**, as `--socket` and `KOMRADE_SOCKET` name one.
- **The fixtures and a screenshot do not count**: they open next to every other window, and bring none to the front.
- **A window of another build comes to the front too, and is never closed for me**: the line says to quit it and to start it again.
  Two builds are told apart by their files, as an update from the sources keeps the number of its version.
- **An app that is open and does not answer within 3 seconds is said to be so**, and nothing starts next to it.
  One that answers what this build does not know is no app that hangs: the line says to quit it in its window.
- **A crash leaves nothing to clean up.**
  Who is open is who holds a lock, in the runtime directory, and the system lets go of it when a process ends.
  The app that holds it listens on a socket next to it, over which another start asks for the window.
  The daemon has no part in it, because the app opens with no daemon running too.
- *Assumed*: when it cannot be told whether the app is open, as in a directory that cannot be written, the window opens all the same.

### The menu bar

The app has two menus in the menu bar of macOS.

| Menu | Has |
|---|---|
| Its own | The services of macOS, "Hide komrade HQ" `⌘H`, "Hide Others" `⌥⌘H`, "Show All" and "Quit komrade HQ" `⌘Q` |
| View | "Refresh" `⌘R` and "Display options", and what macOS adds, such as full screen |

- **`⌘Q` quits at once and asks nothing.**
  [It ends no session](#terminal-panes), and what each workspace had in front is kept first.
- **A menu takes no key from the window**: macOS offers it a key only when the window did nothing with it.
  So `⌘W`, `⌘C`, `⌘V` and every key in a session do what they did.
- *Assumed*: **"Refresh" and "Display options" are grey while something is open over the window**, such as the palette or a dialog, and "Refresh" also while [review does not answer](#connection).

## Undo and redo

`⌘Z` takes back the last thing I set in this window, and `⇧⌘Z` sets it again.

Undo reverses what I set, and never what happened.

| Undo takes back | Undo does not take back | Why not |
|---|---|---|
| Marking a change read or unread. | Finishing a review. | It tells others: an event goes out that an agent or orchestration may act on. I write another review instead. |
| Marking a change seen. | Sending stamps or a review. | The agent has it. |
| Marking a file viewed, or not viewed. | Merging a pull request. | It happened on a forge. |
| An answer to a question, [until it leaves](#taking-an-answer-back). | An answer that left. | Its agent may have read it. I send another one after it. |
| Changing a setting. | Moving through the list or the files, and showing or hiding a panel. | Each has a key that goes back, and undo that jumps the selection around would surprise. |
| In a draft: setting, changing or taking off a [stamp](#stamps), adding, changing or deleting a comment, opening a thread again. | Resolving a thread. | Its agent has it already. "Open again" makes [a new stamp of it](reviewing.md#what-an-agent-does-with-stamps). |
| | A refresh, and anything komrade did by itself. | I did not set it. |

- **The history is the window's, in memory.**
  `komrade_hq_shell` holds it, because a step may be about any feature.
  It is lost when the app quits, and nothing of it is kept or sent anywhere.
- **It holds as many steps as `undo_depth` says**, 100 until someone sets it.
  The oldest step goes when a new one would be one too many.
- **One gesture is one step**, also `R`, which sets two marks.
  `⌘Z` takes back the seen mark and the read mark together, and `⇧⌘Z` sets both again.
  A read mark that `R` did not move stays: it was at that head already, or past it.
  So does one that moved on since, as when I opened the change again at a later head: undo takes it back only from where `R` left it.
  When nobody answers for the second of the two, the step stays, and the same key asks for both once more.
- **A step is an operation and its inverse.**
  The app does not guess the inverse.
  The answer to an operation says what was there before: the read mark that a `mark-read` replaced, with the one that is there now, and the seen mark that a `mark-seen` replaced.
  Undo sends the operation that puts that back.
  An answer that did not leave yet is the exception: nothing was sent, so taking it back sends nothing, and its step goes five seconds after it left.
  Until then `⌘Z` says that it is [too late](#taking-an-answer-back), unless I set something after it.
- **A step is in the history from the key on**, and waits there for what its answer says was there before.
  `⌘Z` right after a key takes back what that key did, and never the step before it: its undo is asked for as soon as the answer is there, before whatever I do next.
- **A stamp that I took off or replaced comes back as it was**, with its number and its words, in one step.
  So does a new stamp that I take back and set again: it keeps its number.
- **Sending drops the steps of what was sent**, so `⌘Z` leaves a stamp that is on its way.
  The steps of a stamp that it had replaced go with it.
  An undo or a redo that waits while its stamp is taken to be sent is not done, and a toast says so: the mail may refuse the stamp, and then it is mine again as it was.
- **A step that is refused goes**, and a [toast](#toasts) says "It was not taken back" or "It was not set again", with why.
  For a stamp it begins with which one and where, as in "Rename on revision.rs:12", and never with its number.
- **A step stays when what stands in its way passes**: review holds no files of the change now, could not read the file or what I wrote, or could not save.
  So does one that nobody answered, and one whose stamp is on its way from another window.
  That review does not know the change passes too, until the change left the inbox: a daemon that just started has yet to find it.
  It is the same for a mark and for a stamp.
  The toast says why, and that the same key tries it once more.
- **A step that is refused twice in a row for the same reason goes all the same**, so it does not hold up the ones before it for ever.
  Its toast says why, with my words if it has some.
  A daemon that does not answer refuses nothing, and neither does a stamp that is on its way, so the step stays then.
- **An undo never loses my words.**
  When a step that has some goes because it was refused, its toast has their first line over "Copy my words", and nothing that is said later takes its place.
- **An undo takes nothing away that another window wrote.**
  When my stamp has other words since, or another one stands where mine would come back, the undo or the redo is refused and changes nothing.
  It is the same for a stamp that I set, take off or ask for again, and for my words: they are refused when I did not see what stands there.
  The words of a field are measured by what was there when I opened it, and the toast has mine to copy.
- **A gesture that changed nothing leaves no step.**
  Marking read what was read is one.
- **Whatever new I set ends what could be redone**, also while a redo waits for its answer: without one it cannot be tried again then.
- **One undo or redo goes out at a time.**
  While one waits for its answer, `⌘Z` and `⇧⌘Z` do nothing.
- **A step goes with its change.**
  When a change leaves the inbox, the steps about it are dropped, except those that have words of mine: undoing one of these hands me the words.
  One that only goes to another row, or that a daemon that just started has yet to say, did not leave.
- **It survives a stream that drops, and a daemon that starts again.**
  Marks are kept by the daemon, so a step still fits what the daemon holds.
- **Undo puts back what I had set, even if the change moved on.**
  Undoing a `mark-seen` after the agent committed again sets the seen mark to the state it had before, and the diff then shows more as new.
- **While a text field has the focus, `⌘Z` and `⇧⌘Z` belong to the text**, and while I am in a terminal they are none of the window's.
- **An answer that the line at the top names comes first**, whatever I set after it, so `⌘Z` takes back what the line names.
  One that did not leave yet and that its own row tells of comes before what I set after it too, but not before a part of a question that I answered after it.
- **A part of a question that I answered has its place among the steps**, the last thing first.
  It is taken back only [at its question](#taking-an-answer-back): elsewhere it is passed over and stays, and in the table of the questions `⌘Z` does nothing while it is the last.
  It is taken back also while an undo or a redo waits for its answer, since it leaves by itself.
- *Assumed*: **an answer that I took back is not set again by `⇧⌘Z`.**
  What I said is a draft at its question then, and `⏎` gives it again.
- *Assumed*: **an undo that nobody answered stays where it was**, also when I set something new meanwhile, so I can try it again.

The sidebar has no "dismiss": a workspace leaves it when it is archived or removed, a pull request when it is merged or closed, and nothing I press in it removes one.

## Settings

A setting is a default that a key can override for the moment.
The app keeps the settings in a file of its own, `hq.toml`, in komrade's configuration directory.
A value in it that is none of its setting counts as the default, and the others stay.

| Setting | Values | Default |
|---|---|---|
| Open a change on | The files since my last look, all files, the overview | The files since my last look |
| List | Shown, hidden, and how wide | Shown |
| Machines in the sidebar | Hidden, grouped by machine | Hidden |
| Files at the side | Shown, hidden | Shown |
| Files | One file, every file | One file |
| Code size | 70% to 200% of the mockup | 100% |
| Terminal text size | The same sizes | 100% |
| Diff | Unified, split, split when wide enough | Split when wide enough |
| Overview | Slides over the code, replaces it | Slides over the code |
| Opening a change marks it read | Yes, or only once every file is viewed or I marked it seen | Yes |
| Changed in | The last day, the last week, the last month, any time | Any time |
| Unread counts | What is pushed, what is here | What is pushed |
| Show | Everything, only with a pull request | Everything |
| First session | Claude with its model and its first message, a plain shell with a command, no session | Claude, with its default model and a first message |
| `undo_depth` | How many steps the undo history holds | 100 |
| Colours of the syntax | Up to how many lines the diff of one file is read for them | 5000 |

Settings are the app's own.
Review knows none of them: the app turns "opening marks it read" into the operation that [sets a read mark](reviewing.md#read-mark).
Changed in, Unread counts and Show are the lines of [Display options](#display-options).
The files at the side, Files, Open a change on, Overview and the code size, which are lines of Display options too, are kept under `[change]` in `hq.toml`, as `file_tree = "shown" | "hidden"`, `files = "one-file" | "all-files"`, `open_on = "since-my-last-look" | "all-files" | "overview"`, `overview = "over-the-code" | "in-place-of-the-code"` and `zoom = 110`, a percentage of the sizes `⌘+` and `⌘−` go through, each time a key or a click changes them.
The size of the text of the terminals is kept in the same way, as `zoom` under `[terminal]`.
What [the dialog](#starting-a-workspace-and-a-session) starts with is what I chose for the last workspace I made, under `[start]`: `first_session = "claude" | "shell" | "none"`, `model = "default" | "largest" | "fastest"`, `first_message = "what-it-starts-from" | "nothing"`, and the last `command`.
The file says its `version`.
In one that says none, `changed_in = "last-week"` counts as not chosen: the builds that wrote it started on the last week, and wrote every line when I changed one.
Review keeps none of them either: it hears which head counts with each follow, and never hears of the window of time.

## Connection

The app follows the live streams of its [home](fleet.md#home) daemon, which reaches the hubs for it.
Review's are the first two kinds:

| Stream | Followed | Says to review |
|---|---|---|
| [The inbox](../architecture/control-plane.md#the-live-state-of-the-inbox), for the head that "Unread counts" names | While the app has a window on the screen. | Someone looks: the feeds work. This head counts as unread. |
| [One change](../architecture/control-plane.md#the-live-state-of-a-change), with the same choice of head | While its workspace is open: its card, the files at the side and Changes are about it. | I look at this change: read its content, fetch its head, keep its pull request current. |
| [The files of a worktree](../architecture/control-plane.md#the-live-state-of-the-files-of-a-worktree) | While `Files` lists them. One that ends is opened again, also when the daemon does not know the worktree yet, and every few seconds when it serves no such stream: a newer daemon may take its place. | Nothing: it is no stream of review. |
| [The sessions](../architecture/control-plane.md#sessions) of its machine | While the app has a window on the screen. | Nothing: it is no stream of review. |
| My mailbox | While the app has a window on the screen. | Nothing. What it said last stays while the daemon is away, and goes when the daemon that answers serves no mail. |
| The newest message of a safehouse | While that safehouse is open in the place that is in front. | Nothing. |

- **Selecting a row that names a branch is following its change, and leaving the row ends the stream.**
  The app sends no operation for either.
  The window is about the selected row, so the app follows the change that the selected row names, by the repository and the branch that are attached to it, and lets go of it when the selection leaves that row.
  A row that names no branch has no change, and nothing is followed for it.
- **Changing "Unread counts" is following another inbox.**
  The app lets go of the stream it has, and follows the one for the other head.
  It sends no operation for it, and review keeps no such choice: two windows with two choices each get their own.
- **The app listens to no event of the daemon.**
  It follows streams, which carry state.
- **The app never fetches.**
  It asks no forge and runs no git: review does both, and the app draws what its streams bring.
- **The content of the open change arrives on its stream.**
  The app holds what each change said, so a change that I come back to is there at once, while its stream opens again.
- **A stream of a change that ends by itself is opened again**, as the stream of the inbox is.
  So is one of a change, or of any other subject, that did not open because the daemon could not find out [who asks](../architecture/control-plane.md#who-asks), ever later while that stays so.
  A change that review does not know is asked for again when the inbox says something new, and when I select its row anew.
  A daemon that just started may be asked for the change before it has read which branches are there, and the inbox says them later.
  It is one question at a time: what the inbox says while there is no answer yet asks once more after that answer, and only when it is "not known".
  The pane goes on saying "Not known" until there is another answer.
- **Following a change does not read it.**
  The app sends `mark-read` only when [Changes is in sight](#changes).
- **The app sends `refresh` when its window comes to the front**, and when I press its key, `⌘R`.
  The command is in the palette, and there is no button.
  When the window comes to the front it asks silently.
- **A refresh that I asked for is said at the bottom of the window**, in the middle, by a short message: "Asking GitHub".
  It says "Asking…" when GitHub is not asked, because I [switched it off](changes.md#a-forge-that-is-switched-off) or it told komrade to wait, and other sources are.
  When no source is asked there is no message.
  It goes when GitHub says how current it is, or when any source does while GitHub is not asked: the rows are read again sooner than GitHub answers.
  "Asking…" goes after 1.6 seconds at the latest, since nothing is waited for.
  "Asking GitHub" goes after 15 seconds at the latest: a source that has nothing new to say changes nothing on the stream, so the app cannot tell that it answered.
- **While the stream is not live the command is not offered**, and the app sends nothing: a stream that opens makes its daemon ask by itself.
  A forge that cannot tell komrade anything is asked then, and what it said before is shown with its age.
- **When a stream said too much at once, the command is offered too**, and opens it again: that of the inbox, the sessions, the fleet, the layouts, my mailbox, the questions, or a change that the window looks at.
- **The app asks for nothing by the clock.**

| State | The app shows |
|---|---|
| Live | The inbox as review has it. |
| Connecting | What it held last, marked as old, while it tries again. |
| No daemon | That no daemon answers, and how to start one. |
| Not served | That the daemon is older than the app and does not serve review. |
| Too large | That the daemon says [more at once](../architecture/control-plane.md#followers) than the app takes, and that a refresh tries again. |
| Not known | For the stream of a change alone: that review does not know a change of that branch. |

Where the files of the selected row would be, the window says why there are none:

| The selected row | The window says |
|---|---|
| Names no branch | That it names no branch, so there is nothing to compare. |
| Names a change that review said nothing of yet | That it waits for review, or how the stream of that change stands when it is not open. |
| Names a change that nobody says a commit of | That no forge knows a pull request of its branch, and no checkout says which commit it is at. |
| Names a branch with no pull request and no base | That there is nothing to compare it with, because nothing says which branch it was started from. |
| Names a change whose commits are on their way | That they are being fetched. |
| Names a change whose diff is [too large](../architecture/control-plane.md#the-live-state-of-a-change) | That it is too large to show, and that a new commit is read again. What else is known of the change stays. |
| Names a change whose commits cannot be fetched | Why: its forge cannot be reached or does not let git read the repository, or it wants a login that git does not have, its ref or its head is gone, komrade has no access of its own, it shares no history with its base, or review's clone failed. |

- **The other features have streams of their own**, followed while what they are about is in sight: a safehouse, the board of a factory, the journal.
  The [terminal](#terminal-panes) of a session is followed for as long as its tab is there, once that was in sight.

- **The app never shows an empty inbox for a broken connection.**
  It keeps what it held and says how old that is, above the cards.
  While the list is hidden, the same notice is under the head of the main area.
- **A stream that opens again starts with a snapshot**, and the selection stays where it was.

## The app as features

All of the above is state and rules, and none of it needs a window.
The app holds it as features, each a crate of its own that has its state and the view that draws it.

| Feature | Crate | Holds |
|---|---|---|
| **The inbox** | `komrade_hq_inbox` | The rows of review as the [cards](#cards) of the list under their [headings](#headings), in the order of what needs me and of their last activity, the selection of a card or a heading, what is collapsed, the search, `Workspaces` and `Inbox`, and the filters of Display options with what they leave out. |
| **The change** | `komrade_hq_change` | What the open workspace changes: its files as the tree at the side, the file I am at, and the diff of that file or of every file, in one column or two. Also the stamps on it, the ring, and what I say. |
| **The terminal** | `komrade_hq_terminal` | The grid of each session that I looked at, from a terminal emulator, for as long as its tab is open, and what is typed into it. |
| **Starting work** | `komrade_hq_start` | The [dialog](#starting-a-workspace-and-a-session): its fields, what the smart input understood, and what will be made. |
| **The Walkie Talkie** | `komrade_hq_mail` | The safehouses I am in, and what I reply there. Also the Walkie Talkie of a workspace. |
| **The Hotline and the Briefing** | `komrade_hq_questions` | What agents ask me and what I decided, their order, and the one I am at. Both screens are views of it. |
| **The board** | `komrade_hq_board` | The board of one factory, its gates, and who works it. Also the tasks of a workspace. |
| **The Komrades** | `komrade_hq_komrades` | Each Komrade and what it is doing. |
| **The journal** | `komrade_hq_journal` | The tail, the entry that is open, what came while I read, the filter, and what is left at each forge. |
| **The fleet** | `komrade_hq_fleet` | Each machine, and what it last said. |

What belongs to no feature is the shell, `komrade_hq_shell`: which place or workspace is in front, where the keys are, and the state of the connection of each stream.
Which factory the window is about is the shell's too: the inbox is told which groups to list, and knows no factory.
It also holds whether the list is shown, and what is open over the window: the palette, the list of every key, or the dialog of a feature, which has the keys until it closes.
The other panels, focus mode, the undo history and the settings join it as they are built.
A tab is a name to the shell, so it knows neither what a session is nor what a change is.
The palette knows no feature: the app hands it what every feature offers.
What I have to send to a message is in the module `replies` of `komrade_hq_mail`, which the app holds beside the mail: what I begin there stays while I go elsewhere.

- **A feature takes two kinds of input**: a command that I gave, and what a live stream or another feature brought.
  It returns its events, and what the window shows of it is a value that it holds and renews when an input changes it.
  A test drives it with plain function calls, and the view around it only draws and listens.
- **Features never name each other.**
  What one says happened is an event, and `komrade_hq` routes it: when the inbox says that the selection came to another row, the change is told to show that row, and the terminal the sessions of its workspace.
  The shell is told which change the window looks at then, and asks for the stream of that change.
  Both know the row by the name the inbox gives it, a `RowId`, and its change by its repository and its branch, a `ChangeRef`: the shell holds those names, and no event carries a bare text or number.
  The change keeps naming the row whose change it shows: it also shows a row that has no change, and it is the app's own state.
  The pull request of a change is no part of its name: it is what the stream of the change says, so a row that names a branch has a change whether a forge knows a pull request of it or not.
- **A feature states its commands as one table**, in the words of the shell: the name of each, what it is about, whether I want it often or it only moves me, its icon, its keys, and when it can be done.
  The window asks each feature in turn what a key runs where the keys are, and no key is bound by two of them in one place.
  The palette and `?` are made from the same table, so a new command is in both by itself.
  What a feature has to go to, such as a workspace or a line of Display options, it offers in the same words, each with the command that choosing it runs.
- **The keys are in one place at a time**, and the shell knows where: in the list or on Changes, where a key is a command, in a text field, where a key is text, or in a session, where a key without `⌘` is typed.
  The text field today is the search of the inbox, which says when the keys go into it and when they leave, and the terminal says the same of its sessions.
- **Which screen is in front is the shell's**: a place, or the open workspace with its tabs.
  Where I was before, and where back and forward lead, is kept there.

What the views share to look alike is no feature either: `komrade_hq_theme` holds every colour of the mockup as a named token, its fonts, its icons and its small elements, `komrade_hq_code` has the colours of code, and `komrade_hq_prose` reads and draws Markdown.

See [the crate layout](../architecture/crates/hq.md#the-app-is-features-and-a-root).

## Aggregates

The app holds one aggregate, and it is all in memory.

| | |
|---|---|
| **Root** | `Hq`, in `komrade_hq`: the state of one window. It is the shell and every feature side by side: `Shell`, `InboxState`, `ChangeState` and the state of each other feature, each of its own crate. |
| **Identifier** | The window. There is one. |
| **Entities** | None. |
| **Value objects** | In the shell: the screen in front, where the keys are, the state of the connection, the tabs and the panes of each workspace, the panels that are shown, the state of the palette, the [undo history](#undo-and-redo), and later focus mode. In the inbox: the selection, what is collapsed, the search, `Workspaces` or `Inbox`, the window of time, whether only items with a pull request are shown, and what the inbox last sent, as the wire types hold it. In the change: the row it shows, what each row changes, the file I am at, how I want a diff laid out, what is selected or which line is marked, the ring while it is open, and what I say while it listens. In the terminal: the grid of each session whose tab I looked at. In the dialog: its fields and what the input was read as. In each place: what it shows, and what is selected in it. |
| **Store** | None. It is live state, and a window that opens again starts from what the stream brings. |

Three small things outlive the window, and each is a root of its own:

| Root | Holds | Kept by |
|---|---|---|
| `Settings` | The value of each setting, the lines of Display options among them. | `komrade_hq`, in `hq.toml`. It is read whole and written whole. |
| `LeftInFront` | Of each workspace that I was in last, by its address: the tab that each pane showed, and the one I was at. | `komrade_hq`, in a file in the data directory, whole. |
| `RecentlyOpened` | The workspaces I opened last, in order. | `komrade_hq`, in a file in the data directory, whole. |

How the tabs are laid out is no root of the app: [the daemon keeps it](workspaces.md#its-tabs-and-panes).
They are the app's own files, and no stores of the [archive](reviewing.md#the-archive): the archive belongs to a daemon, and the app reaches a daemon only through the control plane.
The archive was called the workspace, and [was renamed](../open-questions.md#by-tom-on-2026-12-11).

Invariants:

- The selection names a row of the inbox that is there, or nothing.
- The change shows the row that the inbox has selected.
- Recently opened holds a workspace once.
- One pane has the keys at most.
- A tab is in one pane of its workspace, and a pane has a tab, but for the one pane of a workspace with none.
- A heading is selected only while the list has the keys.
- A step of the undo history names an operation and its inverse, and both name the same change, or it names an answer that did not leave yet.
- A question has one answer at most that waits to leave.

## Decided and open

Decided:

- The app is `komrade_hq`, on `gpui` and `gpui-component`, macOS first.
- The design of the main screen is [`hq-main-screen.html`](../hq-main-screen.html): the list, the open workspace as tabs and panes, and the files at the side.
- A switch at the top of the sidebar chooses one factory or all of them, and the list, the inbox and the search follow it.
- The list is headings and cards: one heading for each project and folder, each with a "+", and a card for each workspace.
- `Inbox` is a filter on the list, and no screen.
- What waits for my answer has two screens: the Hotline, a list with the question that I am at, and the Briefing, one question at a time.
  The word `Hotline` next to `Inbox` leads to both.
- Machines are hidden in the sidebar unless I group by them, and appear where they are the subject.
- HQ has the terminals of my sessions, so I work in one with no terminal window of its own.
- Changes is a tab next to them, and tabs can be dragged into panes.
- One dialog starts a workspace in a project and a folder, which are one input, from a name, a number, a branch or a link, and asks for no repository.
- The palette and the keys stay, and keys are named nowhere else on the screen.
- `N` starts a workspace, and no key goes to the next or the previous file.
- Selecting a row is looking at it: the app follows the change that the selected row names, and its content arrives on that stream.
- [Stamps](#stamps) are set with one letter on the selection, or on the line I clicked, or from a ring, which opens with the right button and is one thin band.
- Words on a stamp can be spoken, with `V`.
- Settings decide the defaults, and keys override them.
- Under a heading, the cards are ordered by what needs me, and then by last activity, the newest first, and my reading is no activity.
- Display options holds a time filter, "Changed in", which the app applies itself, which head counts as unread, which travels with the follow of the inbox, and the filter on pull requests.
- The time filter narrows `Workspaces` and `Inbox` alike, the last line of the list says what it leaves out, and a search looks past it.
- Undo and redo work in memory, in the app, for what I set: my answers, the marks and what I write in a draft, and later the settings.
- The first milestone is for looking: the inbox, the diff, the overview, the stacks and what is new since my last look.
  The keys of review feedback come with the second.

Open:

- [What is assumed of the main screen.](../open-questions.md#what-is-assumed-of-the-main-screen)
- [What is assumed of the Hotline and the Briefing.](../open-questions.md#what-is-assumed-of-the-hotline-and-the-briefing)
- [One question over everything.](../open-questions.md#one-question-over-everything)
- [Allowing a command without its terminal.](../open-questions.md#allowing-a-command-without-its-terminal)
- [Answers as rules.](../open-questions.md#answers-as-rules)
- [An agent that goes on by itself.](../open-questions.md#an-agent-that-goes-on-by-itself)
- [What is assumed of the stamps.](../open-questions.md#what-is-assumed-of-the-stamps)
- [A key for the ring.](../open-questions.md#a-key-for-the-ring)
- [What is assumed of projects.](../open-questions.md#what-is-assumed-of-projects)
- [How a place is reached.](../open-questions.md#how-a-place-is-reached)
- [What the main screen needs of issues.](../open-questions.md#issues-of-a-forge)
- [Syntax highlighting.](../open-questions.md#syntax-highlighting)
- [Whether keys can be rebound.](../open-questions.md#rebinding-keys)
