# The crates of review

In `crates/komrade_review/`.
`komrade_review_forgejo` comes with [the review track](../../plan.md#the-review-track).
See [changes](../../domains/changes.md) and [reviewing](../../domains/reviewing.md).

| Crate | Holds | Depends on |
|---|---|---|
| `komrade_review` | [Review](../../domains/changes.md) as a [state machine](#review-is-a-state-machine): the [changes](../../domains/changes.md#change) it knows, because a source stated a checkout on their branch or a forge delivered their pull request, each with its [heads](../../domains/changes.md#heads), its base and what its forge says of its pull request, the stacks, how current each forge is, which changes someone has open, the marks and what is unread of each head, the content it holds and which heads to fetch, and what I wrote about a change, its [review log](../../domains/reviewing.md#review-log): my draft, its threads with their anchors and stamps, what is on its way, the text that an agent reads of it, and the finished [reviews](../../domains/reviewing.md#reviews) with their verdicts. It holds the vocabulary of the district as value objects that only hold valid values, in words that name no forge, the configuration of review, [the contracts](#the-contracts-of-review) through which forges, its clones and its stores reach it, each with its errors, the stores it needs as one trait, `ReviewStores`, and its [events](../events.md#the-events-of-review), `ReviewEvent`. It reads no worktree, and it has no type for a row, a group, a session or a worktree: those are the inbox's. It looks a pull request or an issue up by its number for the one who asks, finds the open ones by words of their titles, in what it knows and on the forges when it is asked to, and has a forge say the text of one, and keeps nothing of any of these. | `komrade_ddd`, `komrade_kernel`, `komrade_review_diff`, `komrade_text` |
| `komrade_review_inbox` | [The inbox](../../domains/changes.md#inbox), which maps the changes of review and the checkouts of a source to items: a generic view of groups, rows with optional attachments, and the sources with the status of each. It holds what each source of rows stated, reads the branches out of a stated set for review, hears each `ReviewEvent`, and reads what review knows of the change that the event names through a view of review that only reads. It attaches to each row the pull request of its branch, with the [code](../../domains/workspaces.md#a-code-for-a-repository) of its repository when it is told one, or the one that merged it, and its place in its stack, hangs the stacks, gives a change that no checkout has an item, and writes on each row how I stand with it, for the head that a follower asked for, and on each item when it last moved. Later it lists the sessions that the feature `sessions` states under the row of their workspace, and writes on each item the [roll-up](../../domains/sessions.md#status) of their statuses. It holds the contract of a source of rows, `RowSource`, and the names of the inbox: `RowId` and `GroupId`. What names a source, `SourceId`, is review's: review hears which source stated a set of branches. It is a crate of its own so that the compiler keeps a row out of review: it depends on review, and review cannot depend on it. | `komrade_review`, `komrade_kernel` |
| `komrade_review_diff` | The [diff](../../domains/reviewing.md#diff) as plain functions over text: a patch as files, hunks and lines, a patch with every line of its file around it, given the text of that file, [what is new](../../domains/reviewing.md#new-since-my-last-look) between the diff of a seen mark and the diff as it is now, the hash of a file's patch that a viewed mark keeps, the hash of a whole diff, [where a thread sits](../../domains/reviewing.md#where-a-thread-sits) in a new diff given its anchor, and the layout of a hunk as one column or as two. It is a crate of its own because review and the app both use it, and because it reads text that someone else wrote. It does not know whether git or a forge wrote a patch. | — |
| `komrade_review_api` | What review says over the control plane, as types of its own: [every operation](../control-plane.md#the-operations-of-review) with its answer and its error, the inbox as [live state](../control-plane.md#the-live-state-of-review) with its changes, the inbox as a [subject](../control-plane.md#the-live-state-of-the-inbox), named by the head that counts as unread, in which each row says its read state, and the change as a [subject](../control-plane.md#the-live-state-of-a-change) whose live state is its content, in which a file travels as its patch and the ranges of its new lines. Its tests fix the JSON of every operation and every message. | `komrade_control_api`, `komrade_kernel` |
| `komrade_review_server` | The edge of review inside a daemon: the one task that owns the state machine and the inbox, hands review one input at a time, and carries out what it returns. It follows each source of rows and each forge's feed, tells them when someone looks, hands the branches of a stated set to review and then its rows to the inbox, asks a forge for content and review's clones for commits, loads and stores through the stores of the context it is handed, and hands each of review's events to the inbox first and then to whoever it is told to: the daemon puts them on the bus. It is handed the forges of its machine, which may be none, and finds the one of a repository by its host. It binds the operations of `komrade_review_api` to inputs and maps the types of review and of the inbox to the wire's, publishes every change of the inbox, for each head that someone follows it with, and of each followed change under the next revision, and gives the control server what it needs to mount review. It tells review the time. It reads and writes no file itself, and names no bus. This crate does IO. | `komrade_review`, `komrade_review_diff`, `komrade_review_inbox`, `komrade_review_api`, `komrade_control_server`, `komrade_control_api`, `komrade_kernel` |
| `komrade_review_client` | A typed facade over `komrade_control_client` for review: one method for each operation, the live stream of the inbox, and the stream of one change. It re-exports the types of `komrade_review_api` that its methods name. Its only timer is the one of `read-item-text`. This crate does IO. | `komrade_review_api`, `komrade_control_client`, `komrade_control_api` |
| `komrade_review_git` | [Review's own clones](../../domains/changes.md#reviews-own-clone), through `komrade_git`: one bare clone for each repository, at the directory it is handed. It fetches the head of a pull request and its base branch from the address and the ref it is given, keeps each fetched head under a ref, and reads the commits and the diff between a base and a head as patches. A [local head](../../domains/changes.md#heads) is fetched the same way, from the git directory of my clone that its source names, with no network, it counts the commits between two commits, and it reads [one file whole](../../domains/changes.md#the-whole-of-one-file) as a fetched head has it. It fills the contract `Clones`, over the `GitBackend` it is handed: it speaks to git through that contract and its `GitClone` alone. It reads no working tree, searches for no clone of mine and writes into none, and it knows no pull request and never asks a forge's API. It gets in to each forge as its configuration says, by host, and as the user when nothing is said. It works on the blocking pool, and one fetch at a time into one clone. Where a clone is and what its refs are called is sans-IO code. This crate does IO. | `komrade_review`, `komrade_git`, `komrade_kernel` |
| `komrade_review_memory` | The [contracts of review](#the-contracts-of-review) and of the inbox in memory, for tests and for the steps that run over fake data: a source of rows that states what it is told, a forge that delivers the pull requests and the content it is handed, or stays silent, clones that hold the commits and patches of a list, and the stores of review in memory. An implementation of an async contract has an async body, so this code cannot sit in `komrade_review`: it is a crate of its own, and it is not sans-IO, although it touches nothing outside its process. This crate does IO. | `komrade_review`, `komrade_review_inbox`, `komrade_kernel` |
| `komrade_review_github` | GitHub as a [forge](../../domains/changes.md#forges) of review. It fills the contracts of a forge for `github.com`: the [feed](../../domains/changes.md#githubs-feed), the forge's part of the [content](../../domains/reviewing.md#content) of a pull request, and [merging](../../domains/changes.md#merging). GitHub cannot tell komrade anything without a webhook, so its feed asks, with one GraphQL query and a second one for what was merged, when review says that someone looks: when it starts to work, when a pull request is opened on a review screen, and when it is asked to. It has no timer. It asks in rounds, one at a time: the two lists of what concerns me, each pull request whole, page after page up to `review.pull_request_limit`, and it holds nothing between two rounds. For someone who waits it also asks what has a number, its text, and which titles have some words, and it does so while it rests too. It reaches GitHub through `komrade_github` alone: it runs no `gh` and opens no connection. It turns what GitHub says into review's words, and what GitHub refuses into the errors of the contracts. It takes no review: no contract hands it one. Which requests an event leads to, and what an answer changes in the set it holds, is sans-IO code. This crate does IO. | `komrade_review`, `komrade_github`, `komrade_kernel` |
| `komrade_review_forgejo` | Partly built: `ForgejoClient`, which asks a Forgejo what a feed needs and answers in review's words, and which nothing uses yet. Then Forgejo as a forge of review: the same contracts for each Forgejo host of `[review.forges]`, over Forgejo's API, with the token the configuration names. Its [feed](../../domains/changes.md#forgejos-feed) is told: it asks once when it starts to work, and applies the webhooks that the daemon hands it after that. It hands the daemon the route that takes them. This crate does IO. | `komrade_review`, `komrade_kernel` |
| `komrade_review_conformance` | What every store of review does, as one check: the marks, what the forges last said, of each pull request in full too, the review logs, and the diffs that reviews name. The stores in memory and those of the archive pass it. This crate is test support. This crate does IO. | `komrade_review`, `komrade_review_diff`, `komrade_kernel` |

What the target changes in review is small.
A row of the inbox is a [workspace](../../domains/workspaces.md), which the feature `workspaces` states, with the sessions under it that the feature `sessions` states, and the host routes both, so `komrade_daemon`'s own reporter goes.
A finished review states its [verdict](../events.md), which the host routes to orchestration.

Review has two kinds of source, forges and git, and each adapter has one way to what it reads.
A source of rows, today the daemon's `CheckoutReporter` and the features `workspaces` and `sessions` from [step A5](../../plan.md#a5-the-feature-and-the-host), fills the inbox's `RowSource`, and review hears the branches of what it states:

| Adapter | Reads | Through | Fills | How it hears |
|---|---|---|---|---|
| `komrade_review_github` | GitHub, `github.com` | `komrade_github`, which is where GitHub lives in komrade. | `PullRequestFeed`, `PullRequestContent`, `PullRequestMerge` | It asks, when someone looks. No timer. |
| `komrade_review_forgejo`, later | A Forgejo, by its host | Forgejo's API, over HTTP, from the adapter itself. | `PullRequestFeed`, `PullRequestContent` | It is told, by webhooks. |
| `komrade_review_git` | Review's own clones, and the git of each forge | `komrade_git` | `Clones` | It is asked: fetch this head, read this diff. |
| `komrade_review_memory` | Nothing: it holds what a test hands it. | — | All of them | — |

## Review is a state machine

`komrade_review` holds review as one value with one entry point.

```rust
impl Review {
    pub fn handle(&mut self, input: Input, now: Timestamp) -> Outputs;
}
```

The sketch shows the shape of the interface, not its final names.
`Timestamp` is a moment on the wall clock, in UTC, that the caller hands in: not a monotonic instant.

| Input | Comes from |
|---|---|
| `BranchesStated` | A source of checkouts, through the inbox's crate, which reads them out of the rows that the source states: the source, the moment, and each branch with its base, its head commit, the date of that commit and where git finds it. Review hears no row. |
| `Delivered`, `FeedFailed` | The feed of a forge: every pull request that concerns me there, or why the forge could not be asked. |
| `MergesFound` | The feed of a forge: what was merged from the branches that it was asked to look for. |
| `MergedAtAsked` | Another feature, through the host: whether a change was merged at the commit that is checked out. |
| `MergedFromAnswered` | The feed of a forge: what was merged from the branches that review asked after because someone waits, or that it gave no answer in time. |
| `FollowersChanged` | The control server: how many follow the inbox, with any choice of head. While the daemon keeps review current with nothing open, that counts as one. |
| `BringUpToDate`, `ForgeSwitched` | The daemon: ask every forge now, or ask one nothing from now on, or again. |
| `MergeableAnswered`, `MergeIsLate`, `MergeAnswered` | A forge that merges: whether a pull request can be merged, or that it gave no answer in time. That a merge takes longer than I can wait, and what came of it once it ended. |
| `ChangeFollowersChanged` | The control server: how many follow one change. |
| `Fetched`, `FetchFailed` | Review's clones: the commits and the patches of one head, and whether its base was read for them or waits for another fetch, or why they are not there. |
| `FetchedAhead`, `FetchAheadFailed` | Review's clones: that they have a head that nobody looks at yet, with how many commits it has past my read mark and past the commit of my last verdict, or that they do not. |
| `WaitedToFetchAhead` | The edge: the wait for a head that could not be fetched ahead is over. |
| `CommitsLookedFor` | Review's clones: whether they hold the two commits that a read mark or a seen mark is about, and how many commits the one has past the other. |
| `HeadsListed` | Review's clones: the heads that the clone of a repository keeps. |
| `Compared` | The edge: what is new in the files of a change since its seen mark, or that its clone lost what I saw. |
| `ChangeMarksLoaded`, `KnownPullRequestsLoaded`, `ReviewLogLoaded` | The stores: the marks and what the forges last said once at the start, and a review log when it is asked for. A log that could not be loaded is not taken for an empty one, so nothing is written over it, and neither over marks that could not be read. |
| `DiffRead` | Review's clones: what a change does between the two commits that a review is made on, that it is too large to keep, or why it was not read. |
| `DiffSaved`, `DiffsListed` | The stores: whether the diff of a review is kept, and which are. |
| `ReviewLogsListed`, `ReviewLogSaved` | The store of the review logs: which are kept and since when their change is gone, once at the start, and whether a log that it was handed is kept. An answer about my draft waits for that. |
| `KnownContentListed`, `KnownContentLoaded` | The store of what the forges said in full: of which pull requests it keeps something, once at the start, and one root when it is asked for. |
| `DraftAsked` | Someone who does something with my [draft](../../domains/reviewing.md#draft-review): a comment, what is sent, what is resolved. |
| `FilesRead` | Review's clones: the text of the files that have threads, at the head and at its base, or why one was not read. |
| `LookUpAsked`, `TitlesAsked` | Someone who looks a pull request or an issue up, by its number or by words of its title. |
| `ItemsAnswered`, `TitlesAnswered`, `ItemTextAnswered` | The feed of a forge: what it said of these, or that it gave no answer in time. |
| `ContentRead` | The forge's part of the content of one pull request, or why it did not say it. |
| `SessionsChanged`, later | The event of the feature `sessions`, which the host routes: it reaches the inbox as rows, and review not at all, since a session names no branch. |
| An operation | A client, through the control plane. |

| Output | The edge does |
|---|---|
| `FeedWorks`, `FeedRests` | Tells the feed of one forge, by its host, to work or to rest: someone follows the inbox or nobody does, or I switched the forge on or off. |
| `LookAt` | Hands each feed the pull requests of its forge that someone has open. |
| `LookForMerges` | Hands the feed of a forge the branches that checkouts have at a commit that review knows no merge of. |
| `AskMergedFrom` | Asks the feed of one forge what was merged from some branches, and hands the answer back, or that there was none within a short time. |
| `AnswerMergedAt` | Answers the one who asked whether a commit was merged. |
| `AskNow` | Asks the feed of one forge, by its host, at once. |
| `ReadContent` | Asks the forge of a pull request for its part of the content, and hands the answer back. One question for each pull request at a time. |
| `Fetch` | Asks review's clones for the commits and the diff of one head, fetching it when it is not there, and for how many commits it has past my read mark and past the commit of my last verdict: from its forge, or from the git directory of my clone for a local head. |
| `FetchAhead` | Has review's clones [fetch a head ahead](../../domains/reviewing.md#content), of a change that nobody looks at yet, and count its commits from the same two. Its diff is not read. One head of a repository is on its way at a time. |
| `WaitToFetchAhead` | Has the edge wait before that head is asked for ahead again: ever longer for the same head, [up to an hour](../../domains/reviewing.md#content). |
| `LookForCommits` | Asks review's clones whether they hold the two commits that a read mark or a seen mark is about, and how many commits the one has past the other, with no network. |
| `AskItems`, `AskTitles`, `AskItemText` | Asks the feed of one forge what has a number, which titles have some words, or for the text of one, and hands the answer back. |
| `AnswerLookUp`, `AnswerTitles` | Answers the one who looked something up. |
| `ListHeads`, `LetGoOfHeads` | Asks which heads the clone of a repository keeps, once in a run, and has it let go of [the ones that nothing needs](../../domains/changes.md#reviews-own-clone). |
| `Compare` | Has the diff at the seen mark of a followed change read in its clone, and what is new since then worked out with `FilesAtHead::new_since`. That is a plain function of review, and whoever carries this out calls it, on a thread of its own: two diffs of a file that a tool made can take seconds, and a call never waits. |
| `PublishChange` | Sends what one change is now to the followers of that change, under its next revision. |
| `Answer` | Answers the operation it belongs to. |
| `Emit` | Hands on a `ReviewEvent`: something happened to a change. The server hands it to the inbox first, and then on, for another feature to react to. |
| `SaveChangeMarks`, `SaveDiff`, `SaveKnownPullRequests`, `SaveKnownContent`, `SaveReviewLog` | Saves one aggregate root, whole, through its store. |
| `RemoveChangeMarks` | Removes the marks of a change. |
| `NoteSaidAgain` | Notes when a forge said again what is kept of a pull request, and writes none of it. |
| `RemoveKnownContent` | Removes what a forge said of a pull request that is no more among the last ones. |
| `ListReviewLogs` | Says which review logs are kept, once more, when that could not be read at the start: once the store answers again, or with a refresh. |
| `ReadDiff` | Reads what a change does between the two commits that a review is made on, when review does not hold it, and stops at the most that is kept. |
| `ListDiffs`, `RemoveDiff` | Says which diffs are kept, and removes one that no review names. |
| `ReviewLogNotOne` | Says why a log was not saved that nobody could read again. That is a fault of review, and the server logs it. |
| `NoteReviewLogGone`, `EmptyReviewLog` | Notes since when the change of a log is gone, or that it is back, and empties the log of one that is gone for good, whose last numbers stay. |
| `LoadKnownContent`, `LoadReviewLog` | Loads one root that review does not hold in memory. |
| `ReadFiles` | Reads files of a change in review's clones, at the head and at its base: once for each head that has threads, and for each comment that is added or comes back. |
| `AnswerDraft` | Answers the one who did something with my draft. A comment on a place waits for its file. |
| `AskMergeable` | Asks the forge of a pull request whether it can be merged, and hands the answer back, or that there was none within a short time. |
| `Merge` | Has the forge of a pull request merge it as I saw it, once, and hands back what came of it. |

- **A call never waits.**
  `handle` returns at once, with everything that follows from the input.
- **An operation is answered by an output.**
  Most are answered at once, and what arrives later comes on a stream.
  `check-pull-requests`, `read-item-text` and `can-merge` ask a forge, so `handle` returns without their answer, and the output comes once the forge answered or its five seconds are over.
  `merge` answers after twenty seconds at the latest, and the forge ends it in its own time.
  `mark-seen` for a head that review does not hold waits for its clone, and so does a `mark-read` that only moves forward, from a mark at another commit.
  Whatever is asked about either mark of the same change after it waits too: none goes before another.
  `read-file` is another exception: it is no input, and the server answers it from review's clones, because a commit never changes and review has nothing to decide about it.
- **Review sets no timer.**
  Neither does an adapter: GitHub's asks when review says that someone looks, and Forgejo's is told.
  Review reads the time for what it remembers: when a repository was last current, and when a mark may go.
- **Review names a forge by its host, and the edge finds it.**
  `AskNow` carries the host, and an output about one pull request carries its repository, whose host says which forge it is.
  Review knows which hosts have one, so it never asks where nobody can answer.
- **Review publishes no inbox.**
  It says what happened to a change as an event, and the inbox, which hears it, says what the inbox is now.
- **A review produces no output for a forge.**
  Finishing one has its diff read and kept, its log and the marks of the change saved, its followers told and its event said, and nothing else.
  No output and no contract carries a review to a forge, so nothing can send one there by mistake.
- **A forge that says nothing changes nothing.**
  With no `Delivered` ever arriving, review holds what it loaded from disk, and every operation but `merge`, `can-merge` and `read-item-text` works: `check-pull-requests` answers that the forge did not.
- **The same inputs give the same outputs.**
  A test hands in stated branches, deliveries and followers, and compares the changes and the events that come out.

The inbox is a second value, in `komrade_review_inbox`, that the same task owns.

```rust
impl InboxProjection {
    pub fn stated(&mut self, source: &SourceId, stated: RowsStated);
    pub fn heard(&mut self, event: &ReviewEvent);
    pub fn coded(&mut self, codes: BTreeMap<Repository, RepositoryCode>);
    pub fn settle(&mut self, changes: Changes<'_>) -> Settled<'_>;
}
```

- **The inbox takes three things**: what a source of rows stated, the codes of the repositories, and an event of review.
  `heard` is one exhaustive `match`, so a new event does not compile until the inbox says whether it shows anything of it.
- **It is worked out again only after one of these.**
  `settle` is handed a view of review that only reads, `Changes`, and returns the inbox, and the one for each head that counts, when it is another one.
  So whatever an item shows of a change has an event of review behind it.
- **It says what the inbox is for the head that a follower counts**, and the server publishes what changed in it.
  It works out nothing for a head that nobody follows the inbox with.
- **It holds no change, no mark and no pull request.**
  It reads them from review each time, so the two never differ.
- **It reads the branches out of a stated set**, each with its base, its head and where git finds it, so the server can hand them to review before it hands the inbox the rows.

`komrade_review_diff` is plain functions and holds no state.
Each feature of the app has the same shape as review: [the app is features and a root](hq.md#the-app-is-features-and-a-root).

## The contracts of review

`komrade_review` declares what it needs from outside as traits, and holds the errors of each.
The first of the table is the inbox's: `komrade_review_inbox` declares it, and review hears of it only as `BranchesStated`.

| Contract | Review asks | Filled by |
|---|---|---|
| `RowSource`, of the inbox | The rows of one source, as a stream: the whole set and the moment it is as of, each time the source has something to say. It is told to work while someone follows the inbox, to rest while nobody does, and to read everything again on a refresh. A row with a branch says its head commit, the date of that commit and where git finds it, and a row says the moments its source knows of it. | The features `workspaces` and `sessions`, through the routing of the host. Until then: `komrade_daemon`, from the tree of the workspaces and the sessions of its machine. `komrade_review_memory`, from what it is told. |
| `PullRequestFeed` | Rest, or work. These pull requests are open on a review screen. Look for what was merged from these branches. What was merged from this one, asked at once and answered. What has this number in these repositories, which open pull requests and issues have these words in their titles, and the text of what has this number, each asked at once and answered. Ask now. The next delivery, the next merges, what it asked its forge and what that cost, or a failure. | The adapter of each forge: `komrade_review_github`, later `komrade_review_forgejo`. |
| `PullRequestContent` | The forge's part of the content of a pull request: its description, its checks and its timeline. | The adapter of each forge. |
| `Clones` | Fetch this head, from this address and this ref, with the branch it merges into, and say which commit it is compared with. The commits and the diff between this base and this head. That diff alone, up to so many bytes. How many commits this head holds that this commit does not. The whole of the file at this path, as this head has it, or as the base of a head that was fetched has it. Which heads it keeps, and let go of these. | `komrade_review_git`. `komrade_review_memory`, from the heads it is told to hold. |
| `PullRequestMerge` | Whether this pull request can be merged, how, and what stands in the way. Merge it at this head, into this base, with this method, when nothing stands in the way right before, and no check or review came up that I did not see. | The adapter of a forge that can. An adapter may leave it out. |
| `ChangeMarksStore` | Load the marks of every change. Save the marks of this change. Remove them. | `komrade_archive_sqlite`. `komrade_review_memory`, for as long as it lives. |
| `DiffStore` | Which diffs are kept. Load the diff of this state. Save this diff. Remove it. | `komrade_archive_sqlite`. `komrade_review_memory`, for as long as it lives. |
| `KnownPullRequestsStore` | Load what every forge last said. Save what this one said. Remove it. | `komrade_archive_sqlite`. `komrade_review_memory`, for as long as it lives. |
| `KnownContentStore` | Of which pull requests something is kept, and when each was read. Load what a forge last said of this one. Save it. Note that the forge said it again. Remove it. | `komrade_archive_sqlite`. `komrade_review_memory`, for as long as it lives. |
| `ReviewStore` | Which review logs are kept, since when the change of each is gone, how many of its threads wait for me, which diffs it names, which heads it needs because their diff was too large, the number of its last review, and my last verdict. How many are kept besides whose change cannot be read. Load the one of this change. Save it. Note that its change is gone, or back. Empty it, so that only its last numbers stay. | `komrade_review_memory`, for as long as it lives, and `komrade_archive_sqlite`. |

`LocalChanges`, which step 7 built to read the git state of each worktree, is not in this table: step 10 of the first plan removed it.

- **A store works on an aggregate root, and on nothing inside one.**
  The last five are stores, and each loads, saves and removes or empties whole roots of one [aggregate](../../domains/reviewing.md#aggregates): the marks of a change, a kept diff, the known pull requests of a forge, the known content of a pull request, the review log of a change.
  A root may be as small as one value: the [key of the tokens](../../domains/sessions.md#the-key-of-the-tokens) is a root of its own, which is made once, so `TokenKeyStore` has a `load` and a `save`, and no `remove`.
  A store is named after its root, `ChangeMarksStore` as `KnownPullRequestsStore`, and its methods are `load`, `save` and `remove`, with a `list` where not every root is loaded at the start.
  `ReviewStore` has `empty` in place of `remove`.
  No store has a method for a single mark, a single comment or a single pull request.
  Review changes a root in its own state, where the invariants are checked, and hands the store the root as it is then.
- **A contract is a signature without logic.**
  Its methods are async, and `komrade_review` runs none of them: `komrade_review_server` does.
- **An implementation returns only the errors of its contract.**
  The feed fails with a `FeedError`, whatever stood in its way: `NotSignedIn`, `AskedToWait` with a time, or `Unreachable` with a reason.
- **The feed is a stream.**
  Review follows its `next`, and never asks it for a value.
  One adapter is told by its forge and one has to ask, and nothing in review says which.
- **A forge that does not answer leaves what it said.**
  The set of forges may be empty, and then the inbox is too.
- **No contract takes a review.**
  The contracts of a forge bring what the forge knows, and `PullRequestMerge` asks for one thing.
  A review has one way out of review's state: into its own store.
- **A forge is one value that fills the contracts of a forge.**
  One adapter fills them for one kind of forge.
  Merging is a value of its own next to it: a forge may have none, and whoever asks the other can change nothing.
  Whether its feed asks or is told is inside it.
- **The forges of a machine are a closed set.**
  The binary writes it: one variant for each forge crate of its build, GitHub's always and one for each host of `[review.forges]`.
  `komrade_review_server` is handed the set and finds a forge by its host.
  While GitHub's is the only forge crate, the set is its one type.
  No type parameter and no trait object names a forge anywhere else.
- **Every contract has an implementation in memory**, in `komrade_review_memory`.
  Tests, `komrade-dev` and the first steps of the plan run review over it.
- **The contracts are one context.**
  `komrade_review_server` takes them as one trait with an associated type for each, and its facade is concrete.
  A binary writes that context and picks each part.

Adding a forge is a crate and one variant, in the binary.
Nothing in `komrade_review`, the API or the app names a forge.

## One place of a diff

A diff reaches review from git, in [a clone that review keeps](../../domains/changes.md#reviews-own-clone), and from nowhere else.

| Step | Contract | Adapter | Does |
|---|---|---|---|
| Which commits | `PullRequestFeed` | The adapter of the forge | Names the head commit of a pull request, its base, and where git fetches it. |
| The commits | `Clones` | `komrade_review_git` | Fetches that head and the base branch into the clone of the repository, once. |
| The commits of a local head | `RowSource`, `Clones` | The source of the checkout, `komrade_review_git` | The source names the head commit, the git directory and the ref of the branch, and it is fetched from there, with no network. |
| The diff | `Clones` | `komrade_review_git` | Reads the commits and the patches between the merge base and the head. |

`komrade_review` holds the files with their patches as content, `komrade_review_diff` parses them and works out what is new, `komrade_review_api` carries them, and the app lays them out.
No forge hands over a diff, and no worktree is read for one.
