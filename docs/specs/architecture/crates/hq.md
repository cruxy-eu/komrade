# The crates of HQ

In `crates/komrade_hq/`, with the binary `komrade_hq` at the top level.
See [HQ](../../domains/hq.md) and [the app is features and a root](#the-app-is-features-and-a-root).
The board comes with [step D4](../../plan.md#d4-the-board-in-hq), the Komrades with [step E4](../../plan.md#e4-komrades-in-hq) and the fleet with [step F4](../../plan.md#f4-hubs-elsewhere).

| Crate | Holds | Depends on |
|---|---|---|
| `komrade_hq_shell` | What every feature of the app shares, and the state that belongs to none of them: which screen is in front, where the keys are, and how each live stream stands. It has the [history](../../domains/hq.md#undo-and-redo) of what I can take back in a window. It holds the words of a keymap, a binding and a hint, that each feature writes its own keys in, what time it is where the window is drawn, and what the window says of a stream. It says whether the list of the [factories](../../domains/hq.md#the-switch-of-factories) is open, and not which one is chosen. It holds [the tabs](../../domains/hq.md#the-tabs-of-a-workspace) of each workspace that I opened, by their names and their places alone, with what the "+" after them offers, the menu of a session, and which session that I started is still to come to the front. It holds the [panes](../../domains/hq.md#terminal-panes) that they are in too, and works out where each is drawn in the room that the window has, and where a tab lands that I drag. How they are laid out it hears from the daemon, and it draws what I do there at once, before the daemon answers. Later the panels, focus mode and the settings. It also holds what names the things that more than one feature speaks of: a row, a change, a pull request, a file of a change. It is told which change the window looks at, and asks for the stream of that change, as it asks for the streams of the inbox, of the sessions, of the fleet, of the layouts and of my mailbox. It names what several features are told: which projects a list is about (`Within`), and whether I look at the window (`Attention`). It knows no feature. | `komrade_agents`, `komrade_kernel`, `komrade_control_api`, `komrade_workspaces_api` |
| `komrade_hq_inbox` | The inbox as [a feature of the app](../../domains/hq.md#the-app-as-features), whole: the rows of the inbox as [cards](../../domains/hq.md#cards) under their [headings](../../domains/hq.md#headings), with what the live state of the sessions says of each session, in [their order](../../domains/hq.md#the-inbox-list), the selection of a card or a heading, what is collapsed, the projects that it is told to list alone, with how many things need me in each, the search, `Workspaces` and `Inbox`, the filters of [Display options](../../domains/hq.md#display-options) with what they leave out, its commands and its keys, the question before a workspace ends, the events it states, among them which changes left the inbox, and an inbox to show without a daemon, as values of the wire types. It is handed the time, and judges the age of an item then. Its view, the list, is drawn with gpui behind the feature `ui`, on macOS alone for now. Without that feature it is sans-IO. | `komrade_hq_shell`, `komrade_hq_theme`, `komrade_review_api`, `komrade_sessions_api`, `komrade_workspaces_api`, `komrade_control_api`, `komrade_kernel` |
| `komrade_hq_change` | What a row changes as a feature of the app, whole: what the stream of each change says, held by what names the change, the files of the shown row as a tree, every one of its worktrees or only those that changed, the file I am at, the diff of that file laid out in one column or two, [which files are new since my last look and which I viewed](../../domains/hq.md#what-is-new-and-what-i-viewed), with the marks that it asks review for, [the stamps](../../domains/hq.md#stamps) and the words of mine on it, which it asks review for one after the other, [the list](../../domains/hq.md#the-list-of-stamps) of them and what sends them, [the ring](../../domains/hq.md#the-ring) that sets them, [the strip](../../domains/hq.md#finishing-a-review) that finishes a review, what of all that is [a step](../../domains/hq.md#undo-and-redo) that I can take back, [the whole of a file](../../domains/hq.md#the-whole-of-a-file) in its place, [the overview](../../domains/hq.md#the-overview) of its pull request, why there are no files to show when there are none, its commands and its keys, the events it states, and what the changes of the fixtures hold, as values of the wire types. Its view, the file tree and the code with the colours of its syntax, is drawn with gpui behind the feature `ui`, on macOS alone for now. Without that feature it is sans-IO. | `komrade_hq_shell`, `komrade_hq_code`, `komrade_hq_prose`, `komrade_hq_theme`, `komrade_review_api`, `komrade_review_diff`, `komrade_workspaces_api`, `komrade_control_api`, `komrade_kernel` |
| `komrade_hq_code` | The colours of code, for every view of the app that draws some: which language a file is in by its name, and the parts of each line with a colour of the theme. The highlighter is the one of `gpui-component`, with the grammars that the app is built with. It names gpui, and touches nothing outside its process. On macOS alone for now. This crate does IO. | `komrade_hq_theme` |
| `komrade_hq_prose` | What somebody wrote in Markdown, for every view of the app that draws some: a text is read into blocks, each with how far it is set in and the spans of its words. It is only ever text: a link goes to a page of the web or nowhere, an image is a link, and nothing is loaded or run. What reading costs grows with the length of the text and no faster. Its view draws one block with gpui behind the feature `ui`, on macOS alone for now. Without that feature it is sans-IO. | `komrade_hq_theme`, `komrade_text` |
| `komrade_hq_theme` | The look that every view of the app shares: every colour of the mockup as a named token, its fonts, its icons and its small elements. It names gpui, and touches nothing outside its process. On macOS alone for now. This crate does IO. | — |
| `komrade_hq_terminal` | The terminals as a feature of the app, whole: which sessions are in sight and at which one I am, when each is attached to and how its stream stands, the grid of a terminal emulator that is fed its bytes, with the colours to draw, what I select there, and the bytes of what I do with the keys, the mouse and a paste. It says which size the terminal has, and whether that counts for the session, and it names bytes, sizes and ends in types of its own. The emulator is `alacritty_terminal`, which one private module names. It keeps no history, because tmux does. Its view draws the grid with gpui behind the feature `ui`, on macOS alone for now, and turns keys, composed text and the mouse into inputs. Without that feature it is sans-IO. | `komrade_hq_shell`, `komrade_hq_theme`, `komrade_kernel` |
| `komrade_hq_start` | Starting work as a feature of the app, whole: the fields of [the dialog](../../domains/hq.md#starting-a-workspace-and-a-session), its lists and their search, who starts first and with what, what the daemon proposes for what I typed, one question at a time, what came of making it, also when only a part of it is there, its keys, the events it states, and answers of a daemon that is not there, for the fixtures. It decides nothing of workspaces: names, branches and what is there already are what the daemon says. A number or a link is asked about once, when I stop typing. Words are asked about twice: at once in what is known, and on the forges when I stop typing. A question that still waits is dropped when I empty the field, close the dialog or make the workspace. Its view is drawn with gpui behind the feature `ui`, on macOS alone for now. Without that feature it is sans-IO. | `komrade_hq_shell`, `komrade_hq_theme`, `komrade_workspaces_api`, `komrade_fleet_api`, `komrade_sessions_api`, `komrade_start_api`, `komrade_review_api`, `komrade_agents`, `komrade_kernel` |
| `komrade_hq_mail` | The Walkie Talkie as a feature of the app: my safehouses and those of a workspace, the one that is open and how far I read it. It says which message was on the screen, its commands and its keys, and the events it states. Its view, the list and the open safehouse, is drawn with gpui behind the feature `ui`, on macOS alone for now. Without that feature it is sans-IO. In a safehouse I write a reply. Its module `replies` holds the words that I wrote, by the message, for as long as the window is open, and what became of sending them. It gives each reply a number, which stays the same when it goes out again because nobody knows whether it was sent. The app holds one, hands what is in it to the mail, and gives each number its request ID. | `komrade_hq_shell`, `komrade_hq_theme`, `komrade_kernel`, `komrade_walkie_talkie_api`, `komrade_walkie_talkie_listening`, `komrade_control_api` |
| `komrade_hq_questions` | [The Hotline and the Briefing](../../domains/hq.md#the-hotline-and-the-briefing) as one feature of the app, whole: what agents ask me in its order, what is decided, and the one I am at. It holds the rows while I am there, so none moves. It has types of its own for a question, because the screen shows more than the daemon says yet, and makes them of the live state of the questions. It has what I began to say to each question, and says when no key answers. It holds each answer [until it leaves](../../domains/hq.md#taking-an-answer-back), and remembers what became of it. It says how the question in the Briefing moves, and what a turn of the wheel does there. It is one crate for two screens, because they share one state and features never name each other. What an agent wrote it shows with `komrade_hq_prose`, and the code that a question is about in the colours of `komrade_hq_code`. Its views are behind the feature `ui`. Without that feature it is sans-IO. | `komrade_hq_shell`, `komrade_hq_theme`, `komrade_hq_code`, `komrade_hq_prose`, `komrade_questions_api`, `komrade_sessions_api`, `komrade_control_api`, `komrade_kernel` |
| `komrade_hq_board` | The board of a factory as a feature of the app, whole: its tasks in columns, the filter by mission and by project, the card I am at, and the gates that wait for me. Its view is behind the feature `ui`. Without that feature it is sans-IO. | `komrade_hq_shell`, `komrade_orchestration_api`, `komrade_control_api` |
| `komrade_hq_komrades` | The Komrades as a feature of the app, whole: each with what it is doing, its triggers and its missions. Its view is behind the feature `ui`. Without that feature it is sans-IO. | `komrade_hq_shell`, `komrade_komrades_api`, `komrade_fleet_api`, `komrade_control_api` |
| `komrade_hq_journal` | The journal as a feature of the app: the tail, of which it lists the facts or everything by day, the filter by words, by who did it, by topic and by project, the selection, the entry that is open with its conversation and the ways from it, and how many came while I read. It has its commands and its keys, and the words of an entry in columns. It holds the tail only while its place is in front. Its view, the list and the open entry, is drawn with gpui behind the feature `ui`, on macOS alone for now. Without that feature it is sans-IO. The filter by machine, and the totals, come [later](../../plan.md#c4-the-journal-in-hq). | `komrade_hq_shell`, `komrade_hq_theme`, `komrade_kernel`, `komrade_journal_api`, `komrade_control_api` |
| `komrade_hq_fleet` | The fleet as a feature of the app, whole: the machines with what runs on each, the factories with their hub and their projects, and pairing. Its view is behind the feature `ui`. Without that feature it is sans-IO. | `komrade_hq_shell`, `komrade_fleet_api`, `komrade_control_api` |
| `komrade_hq` | The binary `komrade_hq`, on macOS alone for now, and the composition root of the app: it holds the shell and every feature side by side as one state, routes what a feature says happened to the inputs of the others, and opens the window that draws their views on `gpui` and `gpui-component`. It runs the tasks that send operations and follow the live stream, and hands what arrives to the state. It follows the terminal of each session that it is attached to, and asks the daemon to start one, to end one and to open one in my terminal, through `komrade_sessions_client`. It adopts, starts, archives and removes workspaces through `komrade_workspaces_client`, and reads which factories and projects there are through `komrade_fleet_client`, whose live state it follows. It holds [the switch of factories](../../domains/hq.md#the-switch-of-factories) in its sans-IO module `factories`, which joins the fleet and the inbox and tells the inbox which projects to list. It follows my mailbox through `komrade_walkie_talkie_client`, and the journal through `komrade_journal_client` while its place is in front. It follows the safehouse that is open, reads its messages and marks what I read, answers each question of the mail, also one that no daemon answered, and mails the stamps that review handed over. It asks the daemon to change how the tabs of a workspace are laid out, and follows that. It reads and writes the settings, the recently opened and what I left in front in each workspace, at the paths of `komrade_dirs`. It keeps [one window](../../domains/hq.md#one-window) for each daemon with a lock and a socket in its module `only_window`, and its sans-IO module `second_start` says what a start comes to. It decides nothing that a feature can decide. This crate does IO. | `komrade_hq_shell`, `komrade_hq_inbox`, `komrade_hq_change`, `komrade_hq_prose`, `komrade_hq_terminal`, `komrade_hq_theme`, `komrade_review_client`, `komrade_sessions_client`, `komrade_start_api`, `komrade_workspaces_client`, `komrade_fleet_client`, `komrade_control_client`, `komrade_control_api`, `komrade_dirs`, `komrade_logging`, `komrade_kernel`, `komrade_hq_start`, `komrade_hq_mail`, `komrade_hq_questions`, `komrade_walkie_talkie_client`, `komrade_questions_client`, `komrade_journal_client`, `komrade_hq_board`, `komrade_hq_komrades`, `komrade_hq_journal`, `komrade_hq_fleet`, `komrade_orchestration_client`, `komrade_komrades_client` |

The new features of the app depend on `komrade_hq_theme` too, as the inbox and the change do, for what their views share.
Their rows list it once they are built: the theme does IO, and the `sans-io` check does not let the row of a planned sans-IO crate list a crate that does.

## The app is features and a root

The app is built as the daemon is: from features that never name each other, and a composition root that routes what they say.

```mermaid
flowchart BT
  SH["komrade_hq_shell<br/>what every feature shares"]
  TH["komrade_hq_theme<br/>the look"]
  CO["komrade_hq_code<br/>the colours of code"]
  PR["komrade_hq_prose<br/>Markdown as blocks · view (ui)"]
  IN["komrade_hq_inbox<br/>state · view (ui)"]
  CH["komrade_hq_change<br/>state · view (ui)"]
  MA["komrade_hq_mail<br/>state · view (ui)"]
  QU["komrade_hq_questions<br/>state · view (ui)"]
  JO["komrade_hq_journal<br/>state · view (ui)"]
  HQ["komrade_hq<br/>the composition root, and the window"]
  IN --> SH
  CH --> SH
  MA --> SH
  QU --> SH
  QU --> PR
  JO --> SH
  IN -.->|ui| TH
  CH -.->|ui| TH
  CH -.->|ui| CO
  CH --> PR
  PR -.->|ui| TH
  CO --> TH
  MA -.->|ui| TH
  QU -.->|ui| TH
  QU -.->|ui| CO
  JO -.->|ui| TH
  HQ --> IN
  HQ --> CH
  HQ --> MA
  HQ --> QU
  HQ --> JO
  HQ --> SH
  HQ --> TH
  HQ --> PR
```

- **A feature is one crate, whole.**
  `komrade_hq_inbox` holds the state of the inbox and the view that draws it, and `komrade_hq_change` does so for what a row changes.
  Whoever works on a feature works in one crate.
- **The state of a feature is to the app what `komrade_review` is to the daemon.**
  It takes an input and returns its events, and what the window shows of it is a value that it holds:

  ```rust
  impl InboxState {
      pub fn handle(&mut self, input: InboxInput, now: Timestamp) -> Vec<InboxEvent>;
      pub fn view(&self) -> &InboxView;
      pub fn commands(&self) -> Vec<Offer<InboxCommand>>;
      pub fn offers(&self, page: &Page) -> Vec<Offer<InboxCommand>>;
  }
  ```

  `commands` is what can be done now, from the table `COMMANDS` that also holds its keys, and `offers` is what else the palette lists of it.
  A feature that does not decide by the time, as the change, takes the input alone.
- **The view of a feature is behind its cargo feature `ui`.**
  Without it the crate is sans-IO, builds on any system and tests in a moment, and [the `sans-io` check](../crates.md#sans-io-code) holds it to that.
  With it, the crate has a module `ui` that draws the view with gpui: a pane that holds what a view keeps between two frames, such as how far a list is scrolled.
  A view decides nothing: a click runs a command of its feature, through a function that the root hands it.
- **Features never name each other.**
  What one tells the others is an event, a closed enum of its crate: `InboxEvent`, `ChangeEvent`.
  They speak of the same things by names that both know, which the shell holds: a `RowId`, as review states it, a `ChangeRef`, which is a `Repository` and a branch, a `PullRequestRef`, which is a `Repository` and the number of the pull request there, and a `FilePath`.
  A feature turns what it was handed into such a name at its edge, as the inbox does with the rows of the wire, so no event carries a bare text or number.
- **The root routes.**
  `komrade_hq` holds the shell and every feature side by side as one state, `Hq`, in its sans-IO module `hq`.
  One function there takes every event and says which input of which feature it becomes, as the daemon's does:

  ```rust
  pub fn route(event: Event) -> Vec<Routed>;
  ```

  It is an exhaustive `match`, so a new event does not compile until the root says what becomes of it.
  A row that the inbox selects becomes the row that the change shows and the change that the shell looks at, and the search field that takes the keys becomes the focus of the shell.
- **The shell knows no feature.**
  `komrade_hq_shell` holds what belongs to none of them: which screen is in front, where the keys are, and how each stream stands.
  It also holds the words that every feature writes its keys in, so a feature holds its own table of commands, and the root asks each in turn what a key runs where the keys are.
  The palette is there too, over offers that it does not know the makers of: the root joins them, and runs the command that the palette hands back.
  The files of a worktree are too many to be offered: the root tells Changes the words that I look for one by, and Changes offers those that have them.
- **State that two features change, and that neither may own, is a crate of its own, which the root holds and hands to both**: there is none now.
- **The look is shared, and it is no feature.**
  `komrade_hq_theme` holds the tokens, the icons and the small elements of the mockup, so no view names another to look the same.
  `komrade_hq_code` has the colours of code apart from it, since only the views that draw code need its grammars.
  `komrade_hq_prose` reads what somebody wrote in Markdown, and draws it.

`Hq` is what the window drives.

| Input | Comes from | Goes to |
|---|---|---|
| A command | A key, a click or an entry of the palette. | The feature whose command it is. |
| A message of review | The live stream. | The shell, which notes that the stream is live, and the inbox. |
| A message of the fleet | Its live stream. | The shell, which notes that the stream is live, and the switch of factories, which tells the inbox which projects to list. |
| A message of the layouts | Their live stream. | The shell, which draws the tabs as they say. |
| A message of a change | The stream of the change that the selected row names. The fixtures, without a daemon. | The change, and the shell when it is the change that the window looks at: it notes that the stream is live. |
| The stream of a change did not open, or it ended | The task that follows it. | The shell, when it is the change that the window looks at. |
| An answer or an error | An operation that the app sent. `refresh` answers nothing that the state decides on. | The feature that asked: a change of a layout to the shell, an adoption to the inbox. |
| The stream did not open, or it ended | The task that follows the stream. | The shell. |
| The window opened, or came to the front | The window. | The shell. |

| Effect | The app does |
|---|---|
| Refresh | Sends `refresh` through `komrade_review_client`. |
| Follow the stream | Opens the stream of the inbox for the head that "Unread counts" names, with a wait between two tries until it opens, and says each try that failed. One that said too much at once is not opened again until I refresh. The shell asks again when an open stream ends, and when that option changes: the app then lets go of the stream it has. |
| Follow the sessions, the fleet, or the layouts | Opens the live stream of that feature in the same way. |
| Change a layout | Sends `place-tab`, `close-tab` or `share-split` through `komrade_workspaces_client`, and hands the state what came of it. |
| Look at a change, or at none | Lets go of the stream of the change it followed, which ends it, and follows the one of this change through `komrade_review_client`, with the same choice of head, trying as for the inbox. A change that review does not know is not tried again, and neither is one whose stream said too much at once. |
| Mark a change read | Sends `mark-read` with the commit of the head it follows the change with, or of the one head the change has. |
| Store the settings, the recently opened or what I left in front | Writes the file. |
| Open a page, later | Opens a pull request on its forge in the browser. |

- **A key becomes a command in the window, and a command becomes a change in a feature.**
  A keymap is data of its feature, so a test asks what `J` does while the keys are in a text field.
- **The inbox names the wire types of review.**
  It depends on `komrade_review_api` for them, and not on `komrade_review_client`, which does IO.
- **The app works without a daemon.**
  `komrade_hq --fixtures` hands the state the inbox that the inbox holds itself and what the change says its changes hold, as if their streams had brought them.
  The two are joined by the `ChangeRef` of each change, the same value that the inbox says of a selected row.
