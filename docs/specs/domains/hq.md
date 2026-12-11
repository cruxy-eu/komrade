# HQ

HQ is the desktop app: where I oversee the fleet, its sessions and what they changed.
Its crates are `komrade_hq`, its features `komrade_hq_inbox` and `komrade_hq_change`, and what those share: `komrade_hq_shell` and `komrade_hq_theme`.
It is how I look at review.
It is a native window, in the dark and dense look of Linear, and every part of it answers to a key.
The chosen design is the mockup [`pr-review-v2.html`](../pr-review-v2.html).

The app holds no state of review.
It holds what I look at, and this document describes that: the concepts of the app as state, before anything is drawn.

## The window

```text
┌ inbox ─────────┬ strip: status · #104 · title · checks · review · 1/4 · session ┐
│ cruxy/komrade  ├ file tree ─┬ code ─────────────────────────────────────────────┤
│ ● #104 …       │ stream.rs  │ @@ -38,14 +38,32 @@                               │
│ ●  └ #105 …    │ serde.rs   │   38  38   pub async fn serve(…)                  │
│ cruxy/gmq      │            │   39     − let mut changes = …                    │
│   #412 …       │            │       39 + // Subscribe before the snapshot, …    │
└────────────────┴────────────┴ hints: J K next/prev · N P file · I overview ─────┘
```

| Part | Shows |
|---|---|
| **Title bar** | Where the selection is, the [refresh](#connection) button, and how the stream of review stands. |
| **Inbox** | The [inbox](changes.md#inbox) of review, as a narrow list. There is no other navigation. |
| **Strip** | Everything about the selected change that is not code, on one line: the number, the title and the state of its pull request, whether it is a draft, its checks and whether that is old, its branch and its base, its position in its stack, and its session by the name of its tmux session. Later, whether that session is alive, and my last verdict. |
| **File tree** | The files of the change, new ones first, with what is viewed. |
| **Code** | The [diff](reviewing.md#diff) of one file, or of [every file](#every-file) one after the other. It gets all the room that is left. |
| **Overview** | The description, the stack and the timeline. It slides over the code and goes away again. |
| **Hints** | The keys that work right now. |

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
  `--fixtures` shows the inbox that the app holds itself, `--keys` presses keys before the window is drawn, `--size` sets its size in points, and `--diff unified` or `--diff split` lays the diff out.
  `--large`, with `--fixtures`, makes the change of the first row as large as a pull request gets: 1,000 files and 100,000 changed lines.
  Over a daemon, it waits two seconds for the inbox first.
- **The same state draws the same image**, pixel for pixel, so two images that differ show a change.

## Selection

The selection is the one change the window is about, and the file and the line I am at inside it.

- **Moving through the inbox selects.**
  `J` and `K` go to the next and the previous change, and the rest of the window follows at once.
- **A selection survives a change.**
  When the inbox changes under it, the selection stays on the same change.
  When that change leaves the inbox, the selection goes to the row that took its place.
- **A selected change opens on its files**, on the first file that is [new since my last look](reviewing.md#new-since-my-last-look).
  A [setting](#settings) can open it on all files, or on the overview.
- **`N` and `P` go to the next and the previous file.**
  `2 of 3 new` in the strip says where I am.

## Files

The file tree lists the files of the selected change under their folders, and the code shows the diff of the file I am at.

- **The folders nest**, each under the folder that holds it, as in an editor.
  A folder that holds one folder and no file is one row with it, as on a forge: `api/src` is one row while `api` holds nothing else, and two rows once it does.
  Within a folder, its folders and files are in the order the patch first names each, and `N` and `P` go through the files in the order of the tree.
- **A folder collapses and expands** with a click on its row, and `⇧X` collapses the folder of the file I am at, or expands the collapsed folder that holds it.
  A collapsed folder stays as I left it while I look at other changes, and is not kept when the app quits.
  The file I am at in a collapsed folder marks that folder.
- **The tree follows the file I am at**: `N`, `P` and scrolling through every file expand the folders that hold the file they come to, and the tree scrolls it into sight.
  A folder row shows no counts, as in the mockup: its files have theirs.

- **A lockfile or a generated file starts collapsed**, as on a forge.
  A collapsed file shows its header, with what it gains and loses, and none of its lines.
  `X` shows its lines, and so does a click where they would be; `X` again hides them.
- **Any file can be collapsed**, with the same key.
  A file stays as I left it while I look at other files and other changes, and when its change moves on.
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
  A file alone opens at the start of its lines.
- **The code zooms**: `⌘+` and `⌘−` go through 70% to 200% of the size of the mockup, and `⌘0` goes back to it.
  The size is a [setting](#settings), kept in `hq.toml`; it zooms the code and its numbers, and nothing else of the window.
  The number is a constant until the settings exist, and a [setting](#settings) from then on.
- **The code can be selected and copied**, as text in an editor.
  A drag selects from where I pressed to where I let go, shift and a click runs the selection on to there, a double click selects a word and a triple click a line.
  `⌘C` copies it, and `⌘A` selects every line of the code: of the file, or of every file.
  A copy holds the code alone, its lines joined by a line break: no number, no sign and no header of a hunk.
  In two columns a selection stays on the side it started on, old or new, as on a forge, and `⌘A` selects the new side.
  Among every file a selection runs over as many files as I drag it over, and their heads and the notes of collapsed files add nothing.
  The selection is the state's: from a row and a column to another, so a row scrolled out of sight stays selected and is copied, and scrolling sideways or zooming keeps it.
  Anything that lays the code out anew ends it: another file alone, another layout, a file collapsed or expanded.
  It is drawn behind the code in the token `selected_code`.
  `--select 3:4..12:10`, or `old:3:4..12:10` in two columns, selects the code before the window is drawn into an image.
- **The window does no more work than what I look at asks for.**
  What a change does to its files is worked out once, when the files arrive: the tree, and what each file and the whole change gain and lose.
  Collapsing or expanding a folder costs one step for each row in sight.
  Going to another file lays out the diff of that file and nothing else, and a collapsed file is not laid out at all.
  The file tree and the code draw the rows that are in sight.

### Every file

The code shows the diff of one file, or of every file, one after the other in one scroll, as a forge shows a pull request.
`⌥A` goes from one to the other, and so does the line Files of [Display options](#display-options).
The choice is a [setting](#settings), kept in `hq.toml`.

- **Each file is under its own head**: its path, what it gains and loses, and what became of it.
  The head of the file whose lines are at the top stays at the top while I scroll through them.
  A click on a head shows its lines or hides them.
- **A file that shows no lines says why** in one line under its head: it is collapsed, it is no text, or no line of it changed.
  A lockfile or a generated file starts collapsed here too, and `X` or a click shows its lines.
- **`N`, `P` and a click in the tree scroll to the head of a file.**
  The tree follows the file at the top as I scroll, and `N` and `P` go on from there.
  `X` shows or hides the lines of the file at the top, and the code scrolls to its head; a click on a head further down leaves the scroll where it is.
- **Unified and split both work**, and so does split when the code is wide enough.
- **It stays smooth on a pull request of 1,000 files and 100,000 changed lines.**
  When the files arrive, the rows that each file takes in one column and in two are counted, without laying anything out.
  The code is rows of one height: where each file starts is worked out from those counts, and finding the file of a row is a search over those starts.
  A file is laid out and coloured when a row of it comes in sight, and the code keeps the last 32 it coloured.
  Going to a file moves where I am and nothing else; a layout or a fold works out where each file starts again, which costs one step for each file and nothing for each line.
  The syntax of each file is read up to `HIGHLIGHTED_UP_TO_LINES` lines, as for one file.

### The file tree hidden

`⌘1` hides the file tree, and the code takes its width; `⌘1` again shows it.
The line File tree of [Display options](#display-options) does the same.
The choice is a [setting](#settings), kept in `hq.toml`.
`N`, `P` and the hints still work while it is hidden.
The dropdown of a hidden file tree in the strip is not built yet.

## The session of a change

The strip names the session of the selected row as tmux and the session picker name it, `widgets/one` or `gmq/main`, and never by its ID.
A daemon that says no name has the ID shown instead.

- **`T` or a click on it opens that session in my terminal.**
  The app asks the [sessions](../architecture/control-plane.md#sessions) of the daemon to open it, and the daemon opens it as `komrade session open` does: the terminal that shows tmux switches to it, and `[terminal] focus` of my config brings that terminal to the front.
  A session whose tmux session is gone is started again in its worktree first.
- **A row without a session opens nothing**, and the hint `T` is shown only while the selected row has one.
- **Opening is not undone**: it changes nothing that the app holds.

## The inbox list

The app arranges what the inbox hands it: it orders the items, and leaves out the ones a filter does not keep.
An item is a row of a group, with everything under it, and it is judged whole.

```text
Inbox   Unread 3   All 4                          ⌕  ≡     ≡ is Display options. It is lit while it leaves something out.

acme/widgets                                               the group with the newest item comes first
  one · session · #12                         ● 2    3 min   the agent just committed
      #11 the branch below it                 1/2            its stack moves with it, whole
  two · #14 draft                             ●      2 h
  #15 asks for my review                      ●      yesterday   a change with no checkout

acme/gadgets
  scratch                                            4 days   read, so only under All

17 not shown: no change in the last week · 4 unread        the last line. I can select it: Enter widens to the last month.
```

- **The newest comes first.**
  In a group, the item that moved last is on top: the one with the newest [`changed_at`](changes.md#the-last-activity-of-an-item).
  Two that moved at the same moment are listed by their title, and an item with no moment comes last.
  The group with the newest item is first.
  This takes the place of "groups come in the order I worked".
- **Under an item nothing is ordered by time.**
  A stack is in the order of its branches, as the inbox hands it over.
- **The list moves when a message arrives, and never under a key.**
  The selection stays on its item.
- **My reading moves nothing.**
  Opening an item is no activity, so the list does not move while I go through it.
- **Recently opened comes on top.**
  The changes I opened last are listed once more above the groups, as many as a setting says.
  The app remembers them in a file of its own.
- **`Unread` and `All` are two views of the same list.**
  An item is unread when its [`state`](changes.md#read-state) is `unread`.
  `Unread` keeps an item when it is unread, or a row under it is, so a stack stays whole.
  The numbers on `Unread` and `All` count what is listed.
- **A dot marks an unread item**, with the number of `new` beside it when the item has one.
  The app knows nothing of heads: it shows what the item says.
- **Opening an item marks its change read**, when the [setting](#settings) says so.
  The app sends `mark-read` with the commit of the head it follows the change with, or of the one head the change has.
- **`/` searches by words in any order**, over the number, the title, the branch, the author, and the name of the group and its aliases.
  Groups stay visible while one of their rows matches.
  It is the rule of the session picker.
  A search looks past the time filter of [Display options](#display-options), and marks what it found outside the window: I search for one thing by its name.
- **A stack is drawn as a tree**, each change indented under the one it is stacked on.
- **A draft is a row like any other**, marked as a draft.
  An agent's work is in the inbox from the draft it opens when it starts.
- **A pull request with no worktree here is an item like any other**, in the group of its repository.
- **The inbox says how current each of its sources is**: the sessions, and each forge, `GitHub · as of 14:02`, or why it cannot be asked.
  An empty inbox says why it is empty there.
  See [the sources of the inbox](changes.md#the-sources-of-the-inbox).

## Display options

Display options is one menu, opened from the header of the list: a button at the right, next to the search button, with the filter icon.
It is where version 1 of the mockup had its `Display` chip.
Version 2 dropped the chip and still defines the icon, and neither draws the menu.

Each line is a [setting](#settings) of the app, kept in `hq.toml`, so it is the same the next time I open the app.

| In the menu | Values | Starts on | Means |
|---|---|---|---|
| Changed in | The last day, the last week, the last month, any time | The last week | An item is listed when its `changed_at` is that recent: 24 hours, 7 days or 30 days back from now. "Any time" leaves nothing out. |
| Unread counts | What is pushed, what is here | What is pushed | Which [head](changes.md#heads) the read state of each item is worked out against. |
| Show | Everything, only with a pull request | Everything | Whether an item with no pull request is listed. |
| File tree | Beside the code, hidden | Beside the code | Whether the [file tree](#the-file-tree-hidden) is drawn; `⌘1` too. |
| Files | One at a time, all one after the other | One at a time | Whether the code shows [every file](#every-file); `⌥A` too. |
| Code size | Larger, smaller, actual size, with its size now in its title | 100% | How large the code is drawn; `⌘+`, `⌘−` and `⌘0` too. |

The menu is drawn by the inbox, and its last three lines are the change's: the app hands them in, so neither feature names the other.

- **"Changed in" stays in the app.**
  The back end sends every item with its moment, and the app leaves out what is older than the window.
  A window needs only a clock, and the back end has none: an item gets old with no event.
  The app is handed the time with every key and every message, and judges the age then, so an item drops out a little late, and nothing ticks.
- **"Unread counts" travels to the back end.**
  The app follows [the inbox](../architecture/control-plane.md#the-live-state-of-the-inbox) for the head of this option, and the back end answers with one state for each item, worked out against that head.
  When I change the option, the app lets go of the inbox it follows and follows the one for the other choice, which starts with a snapshot.
  The stream of the change I look at is followed with the same choice, so the diff is of the head that the dot counted.
- **Why it starts on what is pushed**: a checkout of mine that is behind its pull request would otherwise hide what was pushed, and a branch with no pull request uses its local head either way.
- **Why a week to start on**: it is what I work on now, with a weekend in it.
  A day empties the list every Monday, and a month keeps most of what I want gone.

What the time filter leaves out, and how the list says so:

| Rule | The app does |
|---|---|
| What is left out | An item whose last activity is older than "Changed in" says, and an item with no moment. |
| A stack | Listed whole or left out whole, by the newest moment of anything in it. |
| A group with nothing left | Not listed, as with every filter. |
| Unread | The time filter narrows `Unread` as it narrows `All`: an unread item is left out like any other. |
| The item I am on | Never left out while it is selected. |
| A search | Looks past the time filter, and marks what it found outside the window. |
| How I see that items are left out | The button of Display options is lit, and the last line of the list says how many are not shown, why, and how many of them are unread: `17 not shown: no change in the last week · 4 unread`. |
| The last line | I can select it, and Enter on it widens the window one step: from the last day to the last week, to the last month, to any time. |

One filter means one thing.
An item is unread because it moved, and a move is activity, so an unread item is in the window until I leave it for as long as the window is.
The last line says that it is still there.

## Panels

A panel is a part of the window that can be shown or hidden.
Each one toggles with a key.

| Panel | Key |
|---|---|
| Inbox | `\` |
| File tree | `⌘1` |
| Overview | `I` |

- **A setting decides the default, a key overrides it on the spot.**
- **The overview remembers where I was.**
  `I` slides it over the code, and `I` again drops back into the diff at the same line.
- **A hidden file tree becomes a dropdown** in the strip, and `⌘P` finds a file by name.

## Focus mode

Focus mode gives the code the whole width.
`F` hides the inbox and the file tree, and the diff becomes split when the window is wide enough.

- **The inbox still works while it is hidden.**
  `J` and `K` move through it, and the strip shows `1 of 6 unread`.
- **`F` again brings back what was open before.**

## Command palette

The command palette opens over everything, with `⌘K`.
It is one search field over three kinds of entries, in this order:

| Kind | Entries |
|---|---|
| **Actions** | What I can do with the selected change: mark it seen, mark it unread, open it on its forge, open its session. Later: review, approve, request changes, send the review to its session, and merge it. |
| **Changes** | Every change of the inbox, to go to. |
| **Go to** | Places to go: a view of the inbox such as *Needs my review*, a panel, the settings. |

- **The selected change is its context.**
  The palette says which one that is, and the actions are about it.
- **It searches by words in any order**, like the inbox.
- **Every entry shows its key**, so the palette teaches the keymap.
- **An action that cannot be done now is not offered.**
  Opening a change on its forge is not offered when no forge knows it, and merging is not offered when the forge cannot be asked.

## Keymap

Every action of the app is a named command, and a key is bound to a command.
A click, a key and an entry of the palette all run the same command.
The bindings are fixed in the first version.

| Key | Command |
|---|---|
| `J` / `K` | Next and previous change |
| `N` / `P` | Next and previous file |
| `X` | Expand or collapse the file I am at |
| `⇧X` | Collapse the folder of the file I am at, or expand it |
| `⌥A` | One file or every file |
| `⌘+` / `⌘−` / `⌘0` | Zoom the code in, out, and back to its size |
| `⌘C` | Copy what I selected of the code |
| `⌘A` | Select every line of the code |
| `⌘R` | [Refresh](#connection): ask review to ask its forges now, also from the search field |
| `/` | Search the inbox |
| `⌘K` | Command palette |
| `⌘P` | Go to a file |
| `\` | Toggle the inbox |
| `⌘1` | Toggle the file tree |
| `I` | Toggle the overview |
| `F` | Focus mode |
| `V` | Mark the file as viewed |
| `⌘Z` | [Undo](#undo-and-redo) |
| `⇧⌘Z` | Redo |
| `C` | Comment on the line, later |
| `R` | I have seen this: set the seen mark. Later, finish the review |
| `⇧A` | Approve, later |
| `⇧R` | Request changes, later |
| `T` | Open the session of the change |
| `⇧T` | Send the review to its session, later |
| `S` | Go to the stack, in the overview |

## Undo and redo

`⌘Z` takes back the last thing I set in this window, and `⇧⌘Z` sets it again.

Undo reverses what I set, and never what happened.

| Undo takes back | Undo does not take back | Why not |
|---|---|---|
| Marking a change read or unread. | Finishing a review. | It tells others: an event goes out that an agent or the factory may act on. I write another review instead. |
| Marking a change seen. | Sending a review to a session. | The agent has it. |
| Marking a file viewed, or not viewed. | Merging a pull request. | It happened on a forge. |
| Changing a setting. | Moving through the inbox or the files, and showing or hiding a panel. | Each has a key that goes back, and undo that jumps the selection around would surprise. |
| Later, in a draft: adding, changing or deleting a comment, resolving or reopening a thread. | A refresh, and anything komrade did by itself. | I did not set it. |

- **The history is the window's, in memory.**
  `komrade_hq_shell` holds it, because a step may be about any feature.
  It is lost when the app quits, and nothing of it is kept or sent anywhere.
- **It holds as many steps as `undo_depth` says**, 100 until someone sets it.
  The oldest step goes when a new one would be one too many.
- **One gesture is one step**, because one gesture is one operation.
- **A step is an operation and its inverse.**
  The app does not guess the inverse.
  The answer to an operation says what was there before: the read mark that a `mark-read` replaced, the seen mark that a `mark-seen` replaced.
  Undo sends the operation that puts that back.
- **A gesture that changed nothing leaves no step.**
  Marking read what was read is one.
- **A new change ends what could be redone.**
- **One undo or redo goes out at a time.**
  While one waits for its answer, `⌘Z` and `⇧⌘Z` do nothing.
- **A step goes with its change.**
  When a change leaves the inbox, the steps about it are dropped.
- **It survives a stream that drops, and a daemon that starts again.**
  Marks are kept by the daemon, so a step still fits what the daemon holds.
- **Undo puts back what I had set, even if the change moved on.**
  Undoing a `mark-seen` after the agent committed again sets the seen mark to the state it had before, and the diff then shows more as new.
- **While a text field has the focus, `⌘Z` and `⇧⌘Z` belong to the text.**

The inbox has no "dismiss": a change leaves it when its pull request is merged or closed, and nothing I press removes one.

## Settings

A setting is a default that a key can override for the moment.
The app keeps the settings in a file of its own, `hq.toml`, in komrade's configuration directory.

| Setting | Values | Default |
|---|---|---|
| Open a change on | The files since my last look, all files, the overview | The files since my last look |
| Inbox while reading | Always shown, hidden when the code has focus, always hidden | Hidden when the code has focus |
| File tree | Beside the code, hidden with a dropdown in the strip | Beside the code |
| Files | One file, every file | One file |
| Code size | 70% to 200% of the mockup | 100% |
| Diff | Unified, split, split when wide enough | Split when wide enough |
| Overview | Slides over the code, replaces it | Slides over the code |
| Opening a change marks it read | Yes, or only once every file is viewed or I marked it seen | Yes |
| Recently opened | How many changes are listed on top | 5 |
| Changed in | The last day, the last week, the last month, any time | The last week |
| Unread counts | What is pushed, what is here | What is pushed |
| Show | Everything, only with a pull request | Everything |
| `undo_depth` | How many steps the undo history holds | 100 |
| Colours of the syntax | Up to how many lines the diff of one file is read for them | 5000 |

Settings are the app's own.
Review knows none of them: the app turns "opening marks it read" into the operation that [sets a read mark](reviewing.md#read-mark).
The last three are the lines of [Display options](#display-options).
File tree, Files and the code size, which are lines of Display options too, are kept under `[change]` in `hq.toml`, as `file_tree = "shown" | "hidden"`, `files = "one-file" | "all-files"` and `zoom = 110`, a percentage of the sizes `⌘+` and `⌘−` go through, each time a key or a click changes them.
Review keeps none of them either: it hears which head counts with each follow, and never hears of the window of time.

## Connection

The app follows two kinds of live stream of its [home](fleet.md#mesh) daemon.

| Stream | Followed | Says to review |
|---|---|---|
| [The inbox](../architecture/control-plane.md#the-live-state-of-the-inbox), for the head that "Unread counts" names | While the app has a window on the screen. | Someone looks: the feeds work. This head counts as unread. |
| [One change](../architecture/control-plane.md#the-live-state-of-a-change), with the same choice of head | While its row is selected: the review screen is about the selected row. | I look at this change: read its content, fetch its head, keep its pull request current. |

- **Selecting a row that names a branch is following its change, and leaving the row ends the stream.**
  The app sends no operation for either.
  The screen is about the selected row, so the app follows the change that the selected row names, by the repository and the branch that are attached to it, and lets go of it when the selection leaves that row.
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
  A change that review does not know is not asked for again until I select its row anew.
- **The app sends `refresh` when its window comes to the front**, and when I press its key, `⌘R`, or click its button.
  The button sits in the title bar, beside how the stream of review stands, where the mockup puts the buttons of the window: a refresh is about that stream, and belongs to no feature.
  Its icon turns from when the app sends `refresh` until review says how current its sources are, and for 15 seconds at most: a forge that fails as it failed before changes nothing on the stream, so the app cannot tell that it answered.
  Any change of the sources ends the wait, also one of a source of rows.
  While the stream is not live the icon is faint, and the app sends nothing: a stream that opens makes its daemon ask by itself.
  A forge that cannot tell komrade anything is asked then, and what it said before is shown with its age.
- **The app asks for nothing by the clock.**

| State | The app shows |
|---|---|
| Live | The inbox as review has it. |
| Connecting | What it held last, marked as old, while it tries again. |
| No daemon | That no daemon answers, and how to start one. |
| Not served | That the daemon is older than the app and does not serve review. |
| Not known | For the stream of a change alone: that review does not know a change of that branch. |

Where the files of the selected row would be, the window says why there are none:

| The selected row | The window says |
|---|---|
| Names no branch | That it names no branch, so there is nothing to compare. |
| Names a change that review said nothing of yet | That it waits for review, or how the stream of that change stands when it is not open. |
| Names a change with no pull request | That no forge knows a pull request of its branch. |
| Names a change whose commits are on their way | That they are being fetched. |
| Names a change whose commits cannot be fetched | Why: its forge cannot be reached, its ref or its head is gone, komrade has no access of its own, it shares no history with its base, or review's clone failed. |

- **The app never shows an empty inbox for a broken connection.**
  It keeps what it held and says how old that is.
- **A stream that opens again starts with a snapshot**, and the selection stays where it was.

## The app as features

All of the above is state and rules, and none of it needs a window.
The app holds it as features, each a crate of its own that has its state and the view that draws it.

| Feature | Crate | Holds |
|---|---|---|
| **The inbox** | `komrade_hq_inbox` | The rows of the inbox as a list in the order of their last activity, the selection, the search, `Unread` and `All`, the filters of Display options with what they leave out, the strip of the selected row, and the choice to open its session. |
| **The change** | `komrade_hq_change` | What the selected row changes: its files as a tree, the file I am at, and the diff of that file in one column or two. |

What belongs to no feature is the shell, `komrade_hq_shell`: which screen is in front, where the keys are, and the state of the connection of each stream.
The panels, focus mode, the palette, the undo history and the settings join it as they are built.

- **A feature takes two kinds of input**: a command that I gave, and what a live stream or another feature brought.
  It returns its events, and what the window shows of it is a value that it holds and renews when an input changes it.
  A test drives it with plain function calls, and the view around it only draws and listens.
- **Features never name each other.**
  What one says happened is an event, and `komrade_hq` routes it: when the inbox says that the selection came to another row, the change is told to show that row.
  The shell is told which change the window looks at then, and asks for the stream of that change.
  Both know the row by the name the inbox gives it, a `RowId`, and its change by its repository and its branch, a `ChangeRef`: the shell holds those names, and no event carries a bare text or number.
  The change keeps naming the row whose change it shows: it also shows a row that has no change, and it is the app's own state.
  The pull request of a change is no part of its name: it is what the stream of the change says, so a row that names a branch has a change whether a forge knows a pull request of it or not.
- **A feature holds its own keys and its own hints**, in the words of the shell.
  The window asks each feature in turn what a key runs where the keys are, and no key is bound by two of them in one place.
  The hints name the keys that move before the keys that act.
- **The keys are in one place at a time**, and the shell knows where: in the window, where a key is a command, or in a text field, where a key is text.
  The one text field today is the search of the inbox, which says when the keys go into it and when they leave.
- **Which screen is in front is the shell's.**
  There is one screen today.
  Where I was before, and where back and forward lead, is kept there once there is a second.

What the views share to look alike is no feature either: `komrade_hq_theme` holds every colour of the mockup as a named token, its fonts, its icons and its small elements.

See [the crate layout](../architecture/crates.md#the-app-is-features-and-a-root).

## Aggregates

The app holds one aggregate, and it is all in memory.

| | |
|---|---|
| **Root** | `Hq`, in `komrade_hq`: the state of one window. It is the shell and every feature side by side: `Shell`, `InboxState` and `ChangeState`, each of its own crate. |
| **Identifier** | The window. There is one. |
| **Entities** | None. |
| **Value objects** | In the shell: the screen in front, where the keys are, the state of the connection, and later the panels that are shown, focus mode, the state of the palette, the [undo history](#undo-and-redo). In the inbox: the selection, the search, `Unread` or `All`, the window of time, whether only items with a pull request are shown, and what the inbox last sent, as the wire types hold it. In the change: the row it shows, what each row changes, the file I am at and how I want a diff laid out. |
| **Store** | None. It is live state, and a window that opens again starts from what the stream brings. |

Two small things outlive the window, and each is a root of its own:

| Root | Holds | Kept by |
|---|---|---|
| `Settings` | The value of each setting, the lines of Display options among them. | `komrade_hq`, in `hq.toml`. It is read whole and written whole. |
| `RecentlyOpened` | The changes I opened last, in order. | `komrade_hq`, in a file in the data directory, whole. |

They are the app's own files, and no stores of the [workspace](reviewing.md#the-workspace): the workspace belongs to a daemon, and the app reaches a daemon only through the control plane.

Invariants:

- The selection names a row of the inbox that is listed, or nothing.
- The change shows the row that the inbox has selected.
- Recently opened holds a change once, and no more of them than its setting says.
- A step of the undo history names an operation and its inverse, and both name the same change.

## Decided and open

Decided:

- The app is `komrade_hq`, on `gpui` and `gpui-component`, macOS first.
- The design is version 2 of the mockups, with its command palette.
- There is no navigation sidebar, only the inbox.
- Selecting a row is looking at it: the app follows the change that the selected row names, and its content arrives on that stream.
- Settings decide the defaults, and keys override them.
- The list is ordered by last activity, the newest first, and my reading is no activity.
- Display options holds a time filter, "Changed in", which the app applies itself, which head counts as unread, which travels with the follow of the inbox, and the filter on pull requests.
- The time filter narrows `Unread` and `All` alike, the last line of the list says what it leaves out, and a search looks past it.
- Undo and redo work in memory, in the app, for what I set: marks and settings first, drafts later.
- The first milestone is for looking: the inbox, the diff, the overview, the stacks and what is new since my last look.
  The keys of review feedback come with the second.

Open:

- [Syntax highlighting.](../open-questions.md#syntax-highlighting)
- [Whether keys can be rebound.](../open-questions.md#rebinding-keys)
