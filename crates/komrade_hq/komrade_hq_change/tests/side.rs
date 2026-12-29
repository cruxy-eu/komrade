//! The files at the side: every file of the worktrees of the shown row, and only the ones that changed.

use komrade_control_api::{Change, Revision, RunId, Snapshot, StreamMessage};
use komrade_hq_change::{
    ChangeCommand, ChangeEvent, ChangeInput, ChangeMessage, ChangeState, FileTree, FilesMessage,
    Fold, FolderPath, Listing, SideNote, Subject, TreeRow,
};
use komrade_hq_shell::{
    Attention, ChangeRef, FilePath, Refusal, RowId, SelectedBy, ShownWorktree, WorkspaceLayout,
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
