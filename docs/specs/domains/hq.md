# HQ

HQ is the desktop app: where I oversee the fleet, its sessions and their pull requests.
Its crates are `komrade_hq` and `komrade_hq_state`.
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
| **Inbox** | The [inbox](pull-requests.md#inbox) of review, as a narrow list. There is no other navigation. |
| **Strip** | Everything about the selected pull request that is not code, on one line: its state, number, title, checks, review state, position in its stack and its session. For a [local change](pull-requests.md#local-change): its branch, its base, what is unpushed and uncommitted, and its session. |
| **File tree** | The files of the pull request, new ones first, with what is viewed. |
| **Code** | The [diff](reviewing.md#diff) of one file. It gets all the room that is left. |
| **Overview** | The description, the stack and the timeline. It slides over the code and goes away again. |
| **Hints** | The keys that work right now. |

## Selection

The selection is the one pull request the window is about, and the file and the line I am at inside it.

- **Moving through the inbox selects.**
  `J` and `K` go to the next and the previous pull request, and the rest of the window follows at once.
- **A selection survives a change.**
  When the inbox changes under it, the selection stays on the same pull request.
  When that pull request leaves the inbox, the selection goes to the row that took its place.
- **A selected pull request opens on its files**, on the first file that is [new since my last review](reviewing.md#new-since-my-last-review).
  A [setting](#settings) can open it on all files, or on the overview.
- **`N` and `P` go to the next and the previous file.**
  `2 of 3 new` in the strip says where I am.

## The inbox list

The app arranges what review hands it.

- **Groups come in the order I worked.**
  The group of the pull request I opened last is first, and the other groups follow in the order review lists them.
- **Recently opened comes on top.**
  The pull requests I opened last are listed once more above the groups, as many as a setting says.
  The app remembers them in a file of its own.
- **`Unread` and `All` are two views of the same list.**
  Unread keeps a stack whole when one pull request of it is unread.
- **`/` searches by words in any order**, over the number, the title, the branch, the author, the name of the group and its aliases, and the labels of the checkouts.
  Groups stay visible while one of their rows matches.
  It is the rule of the session picker.
- **A stack is drawn as a tree**, each pull request indented under the one it is stacked on.
- **A local change is a row like any other.**
  It has a branch mark instead of a number, opens on its diff the same way, and is reviewed the same way: `C`, `R`, the verdicts.

## Panels

A panel is a part of the window that can be shown or hidden.
Each one toggles with a key.

| Panel | Key |
|---|---|
| Inbox | `\` |
| File tree | `⌥F` |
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
| **Actions** | What I can do with the selected pull request: review, approve, request changes, mark unread, send the review to its session, open it on its forge. |
| **Pull requests** | Every pull request of the inbox, to go to. |
| **Go to** | Places to go: a view of the inbox such as *Needs my review*, a panel, the settings. |

- **The selected pull request is its context.**
  The palette says which one that is, and the actions are about it.
- **It searches by words in any order**, like the inbox.
- **Every entry shows its key**, so the palette teaches the keymap.
- **An action that cannot be done now is not offered.**
  What a forge does not allow me on a pull request is not offered, as review says with the content.
  On a local change the palette offers everything but what needs a forge: review, approve, request changes, mark it unread, send the review to its session.

## Keymap

Every action of the app is a named command, and a key is bound to a command.
A click, a key and an entry of the palette all run the same command.
The bindings are fixed in the first version.

| Key | Command |
|---|---|
| `J` / `K` | Next and previous pull request |
| `N` / `P` | Next and previous file |
| `/` | Search the inbox |
| `⌘K` | Command palette |
| `⌘P` | Go to a file |
| `\` | Toggle the inbox |
| `⌥F` | Toggle the file tree |
| `I` | Toggle the overview |
| `F` | Focus mode |
| `V` | Mark the file as viewed |
| `C` | Comment on the line |
| `R` | Finish the review |
| `⇧A` | Approve |
| `⇧R` | Request changes |
| `T` | Open the session of the pull request |
| `⇧T` | Send the review comments to its session |
| `S` | Go to the stack, in the overview |

## Settings

A setting is a default that a key can override for the moment.
The app keeps the settings in a file of its own, `hq.toml`, in komrade's configuration directory.

| Setting | Values | Default |
|---|---|---|
| Open a pull request on | The files since my last review, all files, the overview | The files since my last review |
| Inbox while reviewing | Always shown, hidden when the code has focus, always hidden | Hidden when the code has focus |
| File tree | Beside the code, hidden with a dropdown in the strip | Beside the code |
| Diff | Unified, split, split when wide enough | Split when wide enough |
| Overview | Slides over the code, replaces it | Slides over the code |
| Opening a pull request marks it read | Yes, or only once every file is viewed or the review is finished | Yes |
| Recently opened | How many pull requests are listed on top | 5 |

Settings are the app's own.
Review knows none of them: the app turns "opening marks it read" into the operation that [sets a read mark](reviewing.md#read-mark).

## Connection

The app follows the live stream of its [home](fleet.md#mesh) daemon.

| State | The app shows |
|---|---|
| Live | The inbox as review has it. |
| Connecting | What it held last, marked as old, while it tries again. |
| No daemon | That no daemon answers, and how to start one. |
| Not served | That the daemon is older than the app and does not serve review. |

- **The app never shows an empty inbox for a broken connection.**
  It keeps what it held and says how old that is.
- **A stream that opens again starts with a snapshot**, and the selection stays where it was.

## The app as state

All of the above is state and rules, and none of it needs a window.
The crate `komrade_hq_state` holds it: the selection, the panels, focus mode, the search, the palette, the keymap, the settings and the state of the connection.

It takes two kinds of input: a command that I gave, and a message that a live stream or an answer brought.
It returns what the window shows now, and which operations to send.
A test drives it with plain function calls, and the gpui code around it only draws and listens.
See [the crate layout](../architecture/crates.md#the-app-is-state-and-a-shell).

## Decided and open

Decided:

- The app is `komrade_hq`, on `gpui` and `gpui-component`, macOS first.
- The design is version 2 of the mockups, with its command palette.
- There is no navigation sidebar, only the inbox.
- Settings decide the defaults, and keys override them.

Open:

- [What the first version can do.](../open-questions.md#what-the-first-version-can-do)
- [Syntax highlighting.](../open-questions.md#syntax-highlighting)
- [Whether keys can be rebound.](../open-questions.md#rebinding-keys)
