//! The files at the side: every file of the worktrees of the shown row, and only the ones that changed.

use komrade_control_api::{Change, Revision, RunId, Snapshot, StreamMessage};
use komrade_hq_change::{
    ChangeCommand, ChangeEvent, ChangeInput, ChangeMessage, ChangeState, FOUND_AT_MOST, FileTree,
    FilesMessage, Fold, FolderPath, Found, FoundNote, Listing, SideNote, Subject, TreeRow,
};
use komrade_hq_shell::{
    Attention, ChangeRef, FilePath, Focus, Page, Refusal, RowId, SelectedBy, ShownWorktree, Symbol,
    WorkspaceLayout,
};
use komrade_review_api::{
    ChangeContent, ChangeFiles, ChangedFile, FileMarks, FileStatus, FilesAtHead,
};
use komrade_workspaces_api::{FileList, FileListChange};

const PATCH: &str = "\
diff --git a/src/greeting.rs b/src/greeting.rs
--- a/src/greeting.rs
+++ b/src/greeting.rs
@@ -1 +1 @@
-hello
+good morning
diff --git a/old/notes.md b/old/notes.md
deleted file mode 100644
--- a/old/notes.md
+++ /dev/null
@@ -1 +0,0 @@
-gone
";

fn change_of(repository: &str) -> ChangeRef {
    ChangeRef {
        repository: format!("example.com/acme/{repository}")
            .parse()
            .expect("a repository"),
        branch: "feat/greeting".to_owned(),
    }
}

/// The first message of the stream of a change that does this to its files.
fn content() -> ChangeMessage {
    StreamMessage::Snapshot(Snapshot {
        run: RunId::from_random_bits(1),
        revision: Revision::new(1),
        state: ChangeContent {
            files: ChangeFiles::Ready(FilesAtHead {
                fetched_at: None,
                head: "1".repeat(40),
                base: "0".repeat(40),
                commits: Vec::new(),
                files: vec![ChangedFile {
                    path: "the whole diff".to_owned(),
                    old_path: None,
                    status: FileStatus::Modified,
                    binary: false,
                    added: 0,
                    removed: 0,
                    patch: PATCH.to_owned(),
                }],
                marks: FileMarks::default(),
            }),
            ..ChangeContent::default()
        },
    })
}

fn row() -> RowId {
    RowId::new("workspace:acme/greeting")
}

fn worktree(repository: &str, change: Option<ChangeRef>) -> ShownWorktree {
    ShownWorktree {
        path: format!("/work/acme/greeting/{repository}"),
        change,
    }
}

fn listed(paths: &[&str], left_out: u64) -> FileList {
    FileList::Listed {
        paths: paths.iter().map(|path| (*path).to_owned()).collect(),
        left_out,
    }
}

fn snapshot(revision: u64, state: FileList) -> Box<FilesMessage> {
    Box::new(StreamMessage::Snapshot(Snapshot {
        run: RunId::from_random_bits(1),
        revision: Revision::new(revision),
        state,
    }))
}

fn say(change: &mut ChangeState, worktree: &ShownWorktree, message: Box<FilesMessage>) {
    change.handle(ChangeInput::Files {
        worktree: worktree.path.clone(),
        message,
    });
}

fn tab(change: &mut ChangeState, tab: Attention) -> Vec<ChangeEvent> {
    let (row, by) = (row(), SelectedBy::Me);
    change.handle(ChangeInput::Tab { row, tab, by })
}

fn run(change: &mut ChangeState, command: ChangeCommand) -> Vec<ChangeEvent> {
    change.handle(ChangeInput::Command(command))
}

/// A row with these worktrees, whose terminal is in front, with what review says of each change.
fn showing(worktrees: &[ShownWorktree]) -> ChangeState {
    let layout = match worktrees {
        [_] => WorkspaceLayout::IsWorktree,
        _ => WorkspaceLayout::HoldsWorktrees,
    };
    showing_in(layout, worktrees)
}

fn showing_in(layout: WorkspaceLayout, worktrees: &[ShownWorktree]) -> ChangeState {
    let mut change = ChangeState::new();
    let changes: Vec<ChangeRef> = worktrees
        .iter()
        .filter_map(|it| it.change.clone())
        .collect();
    change.handle(ChangeInput::Worktrees {
        row: row(),
        layout,
        worktrees: worktrees.to_vec(),
    });
    let subject = match changes.first().cloned() {
        None => Subject::Row { row: row() },
        at => Subject::Changes {
            row: row(),
            changes: changes.clone(),
            at,
        },
    };
    let by = SelectedBy::Me;
    change.handle(ChangeInput::Show { subject, by });
    for of in changes {
        let message = Box::new(content());
        change.handle(ChangeInput::Content {
            change: of,
            message,
        });
    }
    tab(&mut change, Attention::Behind);
    change
}

/// Each row in sight at the side, as `depth name`, with `v` before an expanded folder and `>` before a collapsed one,
/// `*` before the row I am at and `!` after a file that changed.
fn side(change: &ChangeState) -> Vec<String> {
    let side = change.side();
    let at = side.at.and_then(|at| side.tree.sight_of(at));
    let rows = (0..side.tree.shown.len()).filter_map(|sight| {
        let (row, fold) = side.tree.in_sight(sight)?;
        let mark = if at == Some(sight) { "*" } else { "" };
        let depth = row.depth();
        Some(match row {
            TreeRow::Folder(folder) => {
                let sign = match fold {
                    Fold::Expanded => "v",
                    Fold::Collapsed => ">",
                };
                format!("{mark}{depth} {sign} {}", folder.name)
            }
            TreeRow::File(file) => format!("{mark}{depth} {}!", file.name),
            TreeRow::Unchanged(file) => format!("{mark}{depth} {}", file.name),
        })
    });
    rows.collect()
}

const PATHS: [&str; 5] = [
    "Cargo.toml",
    "README.md",
    "docs/guide.md",
    "src/greeting.rs",
    "src/lib.rs",
];

#[test]
fn every_file_is_listed_by_name_with_the_ones_that_changed_and_the_folders_of_those_expanded() {
    let gadgets = worktree("gadgets", Some(change_of("gadgets")));
    let mut change = showing(std::slice::from_ref(&gadgets));
    assert_eq!(change.side().note, Some(SideNote::Reading));

    say(&mut change, &gadgets, snapshot(1, listed(&PATHS, 3)));

    assert_eq!(
        side(&change),
        [
            "0 > docs",
            "0 v old",
            "1 notes.md!",
            "0 v src",
            "1 greeting.rs!",
            "1 lib.rs",
            "0 Cargo.toml",
            "0 README.md",
        ]
    );
    assert_eq!(change.side().note, Some(SideNote::LeftOut { files: 3 }));
}

#[test]
fn only_what_changed_is_listed_when_changes_is_in_front_and_until_i_choose_otherwise() {
    let gadgets = worktree("gadgets", Some(change_of("gadgets")));
    let mut change = showing(std::slice::from_ref(&gadgets));
    say(&mut change, &gadgets, snapshot(1, listed(&PATHS, 0)));

    let events = tab(&mut change, Attention::InFront);
    assert_eq!(change.side().listing, Listing::Changed);
    assert_eq!(change.side().lists, [Listing::Files, Listing::Changed]);
    assert_eq!(
        side(&change),
        ["0 v src", "*1 greeting.rs!", "0 v old", "1 notes.md!"]
    );
    let nothing_is_read = ChangeEvent::LooksAtFilesOf { worktrees: vec![] };
    assert!(events.contains(&nothing_is_read), "{events:?}");

    let listing = Listing::Files;
    let events = run(&mut change, ChangeCommand::List { listing });
    let worktrees = vec![gadgets.path];
    assert_eq!(events, [ChangeEvent::LooksAtFilesOf { worktrees }]);
    tab(&mut change, Attention::InFront);
    assert_eq!(change.side().listing, Listing::Files);

    tab(&mut change, Attention::Behind);
    tab(&mut change, Attention::InFront);
    assert_eq!(change.side().listing, Listing::Changed);
}

#[test]
fn a_file_that_changed_opens_and_leaves_the_listing_and_any_other_is_only_selected() {
    let gadgets = worktree("gadgets", Some(change_of("gadgets")));
    let mut change = showing(std::slice::from_ref(&gadgets));
    say(&mut change, &gadgets, snapshot(1, listed(&PATHS, 0)));

    let path = FilePath::new("Cargo.toml");
    let events = run(&mut change, ChangeCommand::SelectUnchanged { path });
    assert_eq!(events, []);
    assert!(side(&change).contains(&"*0 Cargo.toml".to_owned()));

    let path = FilePath::new("old/notes.md");
    let events = run(&mut change, ChangeCommand::SelectFile { path });
    assert!(events.contains(&ChangeEvent::FileChosen));
    tab(&mut change, Attention::InFront);
    assert_eq!(change.side().listing, Listing::Files);
    assert!(side(&change).contains(&"*1 notes.md!".to_owned()));
}

#[test]
fn a_folder_stays_as_i_left_it_in_both_lists() {
    let gadgets = worktree("gadgets", Some(change_of("gadgets")));
    let mut change = showing(std::slice::from_ref(&gadgets));
    say(&mut change, &gadgets, snapshot(1, listed(&PATHS, 0)));

    for path in ["docs", "old"] {
        let path = FolderPath::new(path);
        run(&mut change, ChangeCommand::ToggleFolder { path });
    }
    let rows = side(&change);
    assert_eq!(rows[..4], ["0 v docs", "1 guide.md", "0 > old", "0 v src"]);

    let listing = Listing::Changed;
    run(&mut change, ChangeCommand::List { listing });
    assert_eq!(side(&change), ["0 v src", "1 greeting.rs!", "0 > old"]);
}

#[test]
fn what_comes_and_goes_is_listed_and_a_list_that_is_read_again_stays_until_it_is() {
    let gadgets = worktree("gadgets", None);
    let mut change = showing(std::slice::from_ref(&gadgets));
    assert_eq!(change.side().lists, [Listing::Files]);
    say(&mut change, &gadgets, snapshot(4, listed(&["a", "b"], 0)));
    let moved = |revision| {
        Box::new(StreamMessage::Change(Change {
            revision: Revision::new(revision),
            change: FileListChange::Moved {
                added: vec!["c".to_owned()],
                gone: vec!["a".to_owned()],
                left_out: 0,
            },
        }))
    };

    say(&mut change, &gadgets, moved(4));
    assert_eq!(side(&change), ["0 a", "0 b"]);
    say(&mut change, &gadgets, moved(5));
    assert_eq!(side(&change), ["0 b", "0 c"]);
    say(&mut change, &gadgets, snapshot(5, FileList::Reading));
    assert_eq!(side(&change), ["0 b", "0 c"]);
    assert_eq!(change.side().note, None);
}

#[test]
fn each_of_several_repositories_is_a_folder_and_a_stream_that_is_refused_is_said() {
    let gadgets = worktree("gadgets", Some(change_of("gadgets")));
    let widgets = worktree("widgets", Some(change_of("widgets")));
    let mut change = showing(&[widgets.clone(), gadgets.clone()]);
    say(
        &mut change,
        &gadgets,
        snapshot(1, listed(&["README.md"], 0)),
    );
    change.handle(ChangeInput::FilesRefused {
        worktree: widgets.path,
        refusal: Refusal::NotServed,
    });

    let rows = side(&change);
    assert_eq!(rows[0], "0 v gadgets");
    assert!(rows.contains(&"1 README.md".to_owned()));
    assert!(rows.contains(&"0 v widgets".to_owned()));
    let refused = SideNote::Refused(Refusal::NotServed);
    assert_eq!(change.side().note, Some(refused));
}

#[test]
fn the_one_repository_of_a_workspace_that_can_have_several_is_a_folder_in_both_lists() {
    let gadgets = worktree("gadgets", Some(change_of("gadgets")));
    let mut change = showing_in(
        WorkspaceLayout::HoldsWorktrees,
        std::slice::from_ref(&gadgets),
    );
    let paths = ["README.md", "src/greeting.rs"];
    say(&mut change, &gadgets, snapshot(1, listed(&paths, 0)));
    assert_eq!(
        side(&change),
        [
            "0 v gadgets",
            "1 v old",
            "2 notes.md!",
            "1 v src",
            "2 greeting.rs!",
            "1 README.md",
        ]
    );
    let path = FilePath::new("gadgets/README.md");
    run(&mut change, ChangeCommand::SelectUnchanged { path });
    assert!(side(&change).contains(&"*1 README.md".to_owned()));

    tab(&mut change, Attention::InFront);
    assert_eq!(
        side(&change),
        [
            "0 v gadgets",
            "1 v src",
            "*2 greeting.rs!",
            "1 v old",
            "2 notes.md!",
        ]
    );
    let path = FolderPath::new("gadgets/old");
    run(&mut change, ChangeCommand::ToggleFolder { path });
    let listing = Listing::Files;
    run(&mut change, ChangeCommand::List { listing });
    let rows = side(&change);
    assert_eq!(rows[..3], ["0 v gadgets", "1 > old", "1 v src"]);
    let marked = "*1 README.md".to_owned();
    assert!(rows.contains(&marked), "what I selected there stays so");
}

#[test]
fn a_list_whose_daemon_is_gone_stays_and_says_so_until_it_is_back() {
    let gadgets = worktree("gadgets", None);
    let mut change = showing(std::slice::from_ref(&gadgets));
    say(&mut change, &gadgets, snapshot(1, listed(&["a"], 2)));

    let refusal = Refusal::Unreachable;
    change.handle(ChangeInput::FilesRefused {
        worktree: gadgets.path.clone(),
        refusal,
    });
    assert_eq!(change.side().note, Some(SideNote::Outdated(refusal)));
    assert_eq!(side(&change), ["0 a"]);

    say(&mut change, &gadgets, snapshot(1, listed(&["a"], 2)));
    assert_eq!(change.side().note, Some(SideNote::LeftOut { files: 2 }));
}

#[test]
fn a_row_without_a_worktree_has_what_changed_alone() {
    let mut change = ChangeState::new();
    change.handle(ChangeInput::Show {
        subject: Subject::one(row(), change_of("gadgets")),
        by: SelectedBy::Me,
    });
    change.handle(ChangeInput::Content {
        change: change_of("gadgets"),
        message: Box::new(content()),
    });
    tab(&mut change, Attention::Behind);

    assert_eq!(change.side().lists, [Listing::Changed]);
    assert_eq!(change.side().listing, Listing::Changed);
}

#[test]
fn the_command_shows_the_files_and_lists_only_the_changed_ones_and_then_every_one() {
    let gadgets = worktree("gadgets", Some(change_of("gadgets")));
    let mut change = showing(std::slice::from_ref(&gadgets));
    run(&mut change, ChangeCommand::ToggleFileTree);
    assert_eq!(change.options().file_tree, FileTree::Hidden);

    run(&mut change, ChangeCommand::ToggleListing);
    assert_eq!(change.options().file_tree, FileTree::Shown);
    assert_eq!(change.side().listing, Listing::Changed);
    run(&mut change, ChangeCommand::ToggleListing);
    assert_eq!(change.side().listing, Listing::Files);
}

fn looks_for(change: &mut ChangeState, words: Option<&str>) -> Vec<ChangeEvent> {
    change.handle(ChangeInput::LooksFor(words.map(str::to_owned)))
}

/// The paths of the files that are found, with `!` after one that changed.
fn found(change: &ChangeState) -> Vec<String> {
    let files = change.found().files.iter();
    let files = files.map(|file| match file.is {
        Found::Changed { .. } => format!("{}!", file.path),
        Found::Unchanged => file.path.to_string(),
    });
    files.collect()
}

#[test]
fn a_file_is_found_by_words_in_any_order_the_changed_ones_first_and_both_as_in_the_tree() {
    let gadgets = worktree("gadgets", Some(change_of("gadgets")));
    let mut change = showing(std::slice::from_ref(&gadgets));
    say(&mut change, &gadgets, snapshot(1, listed(&PATHS, 0)));
    assert_eq!(found(&change), [] as [&str; 0], "I look for none");

    for (words, files) in [
        (
            "",
            &[
                "old/notes.md!",
                "src/greeting.rs!",
                "docs/guide.md",
                "src/lib.rs",
                "Cargo.toml",
                "README.md",
            ][..],
        ),
        ("md", &["old/notes.md!", "docs/guide.md", "README.md"]),
        ("RS src", &["src/greeting.rs!", "src/lib.rs"]),
        ("lib src/", &["src/lib.rs"]),
        ("lib docs", &[]),
    ] {
        looks_for(&mut change, Some(words));
        assert_eq!(found(&change), files, "{words}");
        assert_eq!(change.found().note, None);
    }

    looks_for(&mut change, None);
    assert_eq!(found(&change), [] as [&str; 0]);
}

#[test]
fn a_file_whose_name_has_the_words_comes_before_one_whose_folder_does_among_each() {
    let gadgets = worktree("gadgets", Some(change_of("gadgets")));
    let mut change = showing(std::slice::from_ref(&gadgets));
    let paths = [
        "greeting/lib.rs",
        "greeting/mod.rs",
        "notes/lib.rs",
        "src/greeting.rs",
        "src/old_greeting.rs",
        "greetings.toml",
    ];
    say(&mut change, &gadgets, snapshot(1, listed(&paths, 0)));

    looks_for(&mut change, Some("greeting"));
    let names_first = [
        "src/greeting.rs!",
        "src/old_greeting.rs",
        "greetings.toml",
        "greeting/lib.rs",
        "greeting/mod.rs",
    ];
    assert_eq!(found(&change), names_first);
    looks_for(&mut change, Some("greeting lib"));
    assert_eq!(found(&change), ["greeting/lib.rs"]);
    looks_for(&mut change, Some("notes"));
    assert_eq!(found(&change), ["old/notes.md!", "notes/lib.rs"]);
}

#[test]
fn looking_for_a_file_follows_every_file_and_moves_nothing_until_i_choose_one() {
    let gadgets = worktree("gadgets", Some(change_of("gadgets")));
    let mut change = showing(std::slice::from_ref(&gadgets));
    tab(&mut change, Attention::InFront);
    run(&mut change, ChangeCommand::ToggleFileTree);
    let (view, side) = (change.view().clone(), change.side().clone());
    let keys = change.command_for("x", Focus::Tab);

    let worktrees = vec![gadgets.path.clone()];
    let events = looks_for(&mut change, Some(""));
    assert_eq!(events, [ChangeEvent::LooksAtFilesOf { worktrees }]);
    assert_eq!(found(&change), ["old/notes.md!", "src/greeting.rs!"]);
    let reading = FoundNote::Side(SideNote::Reading);
    assert_eq!(change.found().note, Some(reading));
    say(&mut change, &gadgets, snapshot(1, listed(&PATHS, 2)));
    assert_eq!(looks_for(&mut change, Some("lib")), []);
    assert_eq!(found(&change), ["src/lib.rs"]);
    let left_out = FoundNote::Side(SideNote::LeftOut { files: 2 });
    assert_eq!(change.found().note, Some(left_out));

    assert_eq!(change.view(), &view);
    assert_eq!(change.side(), &side);
    assert_eq!(change.command_for("x", Focus::Tab), keys);
    assert_eq!(change.options().file_tree, FileTree::Hidden);
    let worktrees = Vec::new();
    let events = looks_for(&mut change, None);
    assert_eq!(events, [ChangeEvent::LooksAtFilesOf { worktrees }]);
    assert_eq!((change.view(), change.side()), (&view, &side));
}

/// Runs what the line of the palette for the file at `path` does, and then closes the palette, as the app does.
fn choose(change: &mut ChangeState, path: &str) -> Vec<ChangeEvent> {
    let mut offers = change.offers(&Page::FILES).into_iter();
    let line = offers.find(|line| line.words == path);
    let command = line.expect("it is found").command;
    let mut events = run(change, command);
    events.extend(looks_for(change, None));
    events
}

#[test]
fn a_changed_file_that_i_find_opens_and_any_other_is_selected_in_the_tree_of_every_file() {
    let gadgets = worktree("gadgets", Some(change_of("gadgets")));
    let mut change = showing(std::slice::from_ref(&gadgets));
    tab(&mut change, Attention::InFront);
    let paths = ["a/b/c.rs", "a/b/d/e.rs", "src/greeting.rs", "src/lib.rs"];
    say(&mut change, &gadgets, snapshot(1, listed(&paths, 0)));
    looks_for(&mut change, Some("notes"));
    let events = choose(&mut change, "old/notes.md");
    assert!(events.contains(&ChangeEvent::FileChosen), "{events:?}");
    assert_eq!(change.side().listing, Listing::Changed);
    assert!(side(&change).contains(&"*1 notes.md!".to_owned()));

    run(&mut change, ChangeCommand::ToggleFileTree);
    looks_for(&mut change, Some("e.rs"));
    let events = choose(&mut change, "a/b/d/e.rs");
    assert!(!events.contains(&ChangeEvent::FileChosen), "{events:?}");
    assert_eq!(events, [ChangeEvent::OptionsChanged(change.options())]);
    assert_eq!(change.options().file_tree, FileTree::Shown);
    assert_eq!(
        side(&change),
        [
            "0 v a/b",
            "1 v d",
            "*2 e.rs",
            "1 c.rs",
            "0 v old",
            "1 notes.md!",
            "0 v src",
            "1 greeting.rs!",
            "1 lib.rs",
        ]
    );
}

#[test]
fn a_click_on_a_file_leaves_every_folder_as_it_was() {
    let gadgets = worktree("gadgets", Some(change_of("gadgets")));
    let mut change = showing(std::slice::from_ref(&gadgets));
    say(&mut change, &gadgets, snapshot(1, listed(&PATHS, 0)));
    let path = FilePath::new("src/lib.rs");
    run(&mut change, ChangeCommand::SelectUnchanged { path });

    // Nothing in `src` changed any more: it is expanded only when I did that.
    let mut nothing = content();
    if let StreamMessage::Snapshot(snapshot) = &mut nothing
        && let ChangeFiles::Ready(files) = &mut snapshot.state.files
    {
        files.head = "2".repeat(40);
        files.files.clear();
    }
    change.handle(ChangeInput::Content {
        change: change_of("gadgets"),
        message: Box::new(nothing),
    });
    assert_eq!(
        side(&change),
        ["0 > docs", "0 > src", "0 Cargo.toml", "0 README.md"]
    );
}

#[test]
fn a_file_of_one_of_several_repositories_is_found_by_the_name_of_that_too() {
    let gadgets = worktree("gadgets", Some(change_of("gadgets")));
    let widgets = worktree("widgets", None);
    let mut change = showing(&[gadgets.clone(), widgets.clone()]);
    say(&mut change, &gadgets, snapshot(1, listed(&PATHS, 0)));
    say(&mut change, &widgets, snapshot(1, listed(&PATHS, 0)));

    looks_for(&mut change, Some("greeting"));
    let both = ["gadgets/src/greeting.rs!", "widgets/src/greeting.rs"];
    assert_eq!(found(&change), both);
    looks_for(&mut change, Some("widgets lib"));
    assert_eq!(found(&change), ["widgets/src/lib.rs"]);
    choose(&mut change, "widgets/src/lib.rs");
    let rows = side(&change);
    let at = rows.iter().position(|row| row == "*2 lib.rs");
    assert!(at > rows.iter().position(|row| row == "0 v widgets"));
}

#[test]
fn the_first_of_many_files_are_listed_and_it_says_that_there_are_more() {
    let gadgets = worktree("gadgets", None);
    let mut change = showing(std::slice::from_ref(&gadgets));
    let paths: Vec<String> = (0..=FOUND_AT_MOST)
        .map(|at| format!("{at:04}.rs"))
        .collect();
    let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
    say(&mut change, &gadgets, snapshot(1, listed(&paths, 0)));

    looks_for(&mut change, Some("rs"));
    assert_eq!(found(&change), paths[..FOUND_AT_MOST]);
    assert_eq!(change.found().note, Some(FoundNote::More));
    say(&mut change, &gadgets, snapshot(2, listed(&paths[1..], 0)));
    assert_eq!(found(&change), paths[1..]);
    assert_eq!(change.found().note, None, "that is all of them");
}

#[test]
fn a_file_that_i_find_is_drawn_as_at_the_side_deleted_or_viewed() {
    let gadgets = worktree("gadgets", Some(change_of("gadgets")));
    let mut change = showing(std::slice::from_ref(&gadgets));
    say(&mut change, &gadgets, snapshot(1, listed(&PATHS, 0)));
    looks_for(&mut change, Some("s"));
    let drawn = |change: &ChangeState| {
        let offers = change.offers(&Page::FILES).into_iter();
        let drawn = offers.map(|line| (line.title, line.symbol.expect("each has one")));
        drawn.take(3).collect::<Vec<_>>()
    };
    let as_it_is = |notes, greeting| {
        let lib = ("lib.rs".to_owned(), Symbol::File);
        let notes = ("notes.md".to_owned(), notes);
        [notes, ("greeting.rs".to_owned(), greeting), lib]
    };
    assert_eq!(drawn(&change), as_it_is(Symbol::GoneFile, Symbol::File));

    let mut viewed = content();
    if let StreamMessage::Snapshot(snapshot) = &mut viewed
        && let ChangeFiles::Ready(files) = &mut snapshot.state.files
    {
        let paths = ["old/notes.md", "src/greeting.rs"];
        files.marks.viewed = paths.map(str::to_owned).into_iter().collect();
    }
    change.handle(ChangeInput::Content {
        change: change_of("gadgets"),
        message: Box::new(viewed),
    });
    let both_are_viewed = as_it_is(Symbol::ViewedGoneFile, Symbol::ViewedFile);
    assert_eq!(drawn(&change), both_are_viewed);
}
