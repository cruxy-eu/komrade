//! Scenarios that hand review and the inbox the rows of a source and the deliveries of forges,
//! as review's server does, and compare the inbox.

#[expect(
    dead_code,
    reason = "the scene is shared, and these scenarios use a part of it"
)]
mod common;

use common::{DEFAULT_BRANCH, Desk, HEAD, Outline, Scene};
use komrade_kernel::{Repository, RepositoryCode, SessionId};
use komrade_review::{
    BranchName, CommitId, Concern, Delivery, FeedError, FetchSource, ForgeHost, ForgeStack, Input,
    KnownSince, LocalHead, MergedBranch, MergedPullRequest, MergesFound, PullRequestNumber,
    PullRequestSummary, Review, ReviewConfig, ReviewEvent, SourceId, SourceStatus, Unmerged,
    UnmergedState,
};
use komrade_review_inbox::{
    Adoption, Attachment, CheckoutAt, GroupId, Inbox, InboxProjection, RowId, RowsStated,
    StatedGroup, StatedRow,
};

#[test]
fn before_anything_is_said_the_inbox_is_empty_and_names_its_sources() {
    let desk = Scene::desk();

    assert_eq!(
        Outline(desk.inbox()).to_string(),
        "\
Sessions: waiting
Example: waiting
"
    );
}

#[test]
fn a_row_needs_a_name_and_a_title_and_nothing_else() {
    let scene = Scene::new();
    let mut desk = Scene::desk();
    let in_a_group = StatedRow {
        group: Some(StatedGroup {
            id: GroupId::new("notes"),
            title: Some("Notes".to_owned()),
        }),
        badges: vec!["new".to_owned()],
        ..StatedRow::new(RowId::new("note:2"), "call the plumber")
    };

    desk.state(
        &Scene::sessions(),
        scene.rows(
            0,
            vec![StatedRow::new(RowId::new("note:1"), "read me"), in_a_group],
        ),
        scene.at(0),
    );

    assert_eq!(
        Outline(desk.inbox()).to_string(),
        "\
Sessions: current at 2026-11-30T09:00:00Z
Example: waiting
no title ()
  read me
Notes (notes)
  call the plumber [new]
"
    );
}

#[test]
fn a_row_that_names_a_branch_gets_its_pull_request_and_a_pull_request_with_no_checkout_an_item() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let gadgets = scene.gadgets();
    let mut desk = Scene::desk();
    let asks_my_review = PullRequestSummary {
        concern: Some(Concern::AsksMyReview),
        ..scene.pull_request(&gadgets, 7, "feature/theirs", DEFAULT_BRANCH)
    };
    let a_draft = PullRequestSummary {
        draft: true,
        ..scene.pull_request(&widgets, 1, "feature/one", DEFAULT_BRANCH)
    };

    desk.state(
        &Scene::sessions(),
        scene.rows(
            0,
            vec![
                scene.worktree(&widgets, DEFAULT_BRANCH),
                scene.worktree(&widgets, "feature/one"),
            ],
        ),
        scene.at(0),
    );
    desk.handle(
        Input::Delivered(scene.delivery(vec![
            a_draft,
            scene.pull_request(&widgets, 2, "feature/elsewhere", DEFAULT_BRANCH),
            asks_my_review,
        ])),
        scene.at(1),
    );

    assert_eq!(
        Outline(desk.inbox()).to_string(),
        "\
Sessions: current at 2026-11-30T09:00:00Z
Example: current at 2026-11-30T09:01:00Z
acme/widgets (project:widgets)
  main | worktree /work/widgets/main | branch main
  feature/one | worktree /work/widgets/feature/one | branch feature/one onto main | pr #1 draft
  change 2 | branch feature/elsewhere onto main | pr #2
acme/gadgets (repository:example.com/acme/gadgets)
  change 7 | branch feature/theirs onto main | pr #7
",
        "one is in the group that holds a checkout of its repository, and one in a group named after its repository"
    );
}

#[test]
fn a_row_says_that_its_worktree_is_not_adopted_where_its_source_did() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut desk = Scene::desk();
    let not_adopted = StatedRow {
        adoption: Some(Adoption::NotAdopted),
        ..scene.worktree(&widgets, "feature/one")
    };
    let under_it = StatedRow {
        parent: Some(not_adopted.id.clone()),
        adoption: Some(Adoption::NotAdopted),
        ..scene.worktree(&widgets, "feature/two")
    };

    desk.state(
        &Scene::sessions(),
        scene.rows(
            0,
            vec![
                not_adopted,
                under_it,
                scene.worktree(&widgets, DEFAULT_BRANCH),
            ],
        ),
        scene.at(0),
    );

    assert_eq!(
        Outline(desk.inbox()).to_string(),
        "\
Sessions: current at 2026-11-30T09:00:00Z
Example: waiting
acme/widgets (project:widgets)
  feature/one (not adopted) | worktree /work/widgets/feature/one | branch feature/one
    feature/two (not adopted) | worktree /work/widgets/feature/two | branch feature/two
  main | worktree /work/widgets/main | branch main
"
    );
}

#[test]
fn a_row_says_which_repositories_can_join_its_workspace_as_its_source_does() {
    let scene = Scene::new();
    let mut desk = Scene::desk();
    let workspace = StatedRow {
        can_join: vec![scene.gadgets()],
        ..scene.worktree(&scene.widgets(), "feature/one")
    };

    desk.state(
        &Scene::sessions(),
        scene.rows(0, vec![workspace]),
        scene.at(0),
    );

    let rows = &desk.inbox().groups[0].rows;
    assert_eq!(rows[0].can_join, [scene.gadgets()]);
}

#[test]
fn a_pull_request_has_the_code_of_its_repository_wherever_it_is_listed_while_there_is_one() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut desk = Scene::desk();
    desk.state(
        &Scene::sessions(),
        scene.rows(0, vec![scene.worktree(&widgets, "feature/one")]),
        scene.at(0),
    );
    desk.handle(
        Input::Delivered(scene.delivery(vec![
            scene.pull_request(&widgets, 1, "feature/one", DEFAULT_BRANCH),
            scene.pull_request(&widgets, 2, "feature/two", "feature/one"),
            scene.pull_request(&widgets, 3, "feature/elsewhere", DEFAULT_BRANCH),
            scene.pull_request(&scene.gadgets(), 7, "feature/theirs", DEFAULT_BRANCH),
        ])),
        scene.at(1),
    );
    let with_none = Outline(desk.inbox()).to_string();

    desk.code([(widgets, RepositoryCode::new("w").unwrap())]);
    let coded = Outline(desk.inbox()).to_string();
    desk.code([]);

    let expected = ["#1", "#2", "#3"]
        .into_iter()
        .fold(with_none.clone(), |outline, number| {
            outline.replace(&format!("pr {number}"), &format!("pr w{number}"))
        });
    assert_eq!(coded, expected);
    assert_eq!(coded.matches("pr w#").count(), 3, "{coded}");
    assert!(coded.contains("pr #7"), "{coded}");
    assert_eq!(Outline(desk.inbox()).to_string(), with_none);
}

#[test]
fn a_pull_request_is_attached_to_its_row_whichever_of_the_two_is_said_first() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let stated = || scene.rows(0, vec![scene.worktree(&widgets, "feature/one")]);
    let delivered = || {
        Input::Delivered(scene.delivery(vec![scene.pull_request(
            &widgets,
            1,
            "feature/one",
            DEFAULT_BRANCH,
        )]))
    };

    let mut row_first = Scene::desk();
    row_first.state(&Scene::sessions(), stated(), scene.at(1));
    row_first.handle(delivered(), scene.at(1));
    let mut pull_request_first = Scene::desk();
    pull_request_first.handle(delivered(), scene.at(1));
    assert_eq!(
        Outline(pull_request_first.inbox()).to_string(),
        "\
Sessions: waiting
Example: current at 2026-11-30T09:01:00Z
acme/widgets (repository:example.com/acme/widgets)
  change 1 | branch feature/one onto main | pr #1
",
        "until a checkout has its branch, the pull request has an item of its own"
    );
    pull_request_first.state(&Scene::sessions(), stated(), scene.at(1));

    assert_eq!(row_first.inbox(), pull_request_first.inbox());
    assert_eq!(
        Outline(row_first.inbox()).to_string(),
        "\
Sessions: current at 2026-11-30T09:00:00Z
Example: current at 2026-11-30T09:01:00Z
acme/widgets (project:widgets)
  feature/one | worktree /work/widgets/feature/one | branch feature/one onto main | pr #1
"
    );
}

#[test]
fn the_same_rows_twice_change_nothing_and_an_older_set_is_left_out() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut desk = Scene::desk();
    let stated = || scene.rows(5, vec![scene.worktree(&widgets, "feature/one")]);

    desk.state(&Scene::sessions(), stated(), scene.at(5));
    let first = desk.inbox().clone();
    desk.state(&Scene::sessions(), stated(), scene.at(6));
    desk.state(&Scene::sessions(), scene.rows(4, Vec::new()), scene.at(7));
    assert_eq!(*desk.inbox(), first);

    desk.state(&Scene::sessions(), scene.rows(8, Vec::new()), scene.at(9));
    assert_eq!(
        Outline(desk.inbox()).to_string(),
        "\
Sessions: current at 2026-11-30T09:08:00Z
Example: waiting
"
    );
}

#[test]
fn each_source_states_its_own_rows_and_one_that_the_inbox_does_not_have_states_none() {
    let scene = Scene::new();
    let notes = SourceId::new("notes");
    let mut desk = Desk::new(
        [
            (Scene::sessions(), "Sessions".to_owned()),
            (notes.clone(), "Notes".to_owned()),
        ],
        [],
    );
    desk.state(
        &Scene::sessions(),
        scene.rows(
            0,
            vec![StatedRow::new(RowId::new("session:1"), "a session")],
        ),
        scene.at(0),
    );
    desk.state(
        &notes.clone(),
        scene.rows(1, vec![StatedRow::new(RowId::new("note:1"), "a note")]),
        scene.at(1),
    );

    let before = desk.inbox().clone();
    desk.state(
        &SourceId::new("nobody"),
        scene.rows(2, vec![StatedRow::new(RowId::new("stray"), "a stray")]),
        scene.at(2),
    );
    assert_eq!(*desk.inbox(), before);
    desk.state(&notes, scene.rows(3, Vec::new()), scene.at(3));

    assert_eq!(
        Outline(desk.inbox()).to_string(),
        "\
Notes: current at 2026-11-30T09:03:00Z
Sessions: current at 2026-11-30T09:00:00Z
no title ()
  a session
"
    );
}

#[test]
fn the_stack_of_a_row_s_branch_hangs_under_it_and_a_change_outside_it_has_an_item_of_its_own() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut desk = Scene::desk();

    desk.state(
        &Scene::sessions(),
        scene.rows(0, vec![scene.worktree(&widgets, "feature/two")]),
        scene.at(0),
    );
    desk.handle(
        Input::Delivered(scene.delivery(vec![
            scene.pull_request(&widgets, 1, "feature/one", DEFAULT_BRANCH),
            scene.pull_request(&widgets, 2, "feature/two", "feature/one"),
            scene.pull_request(&widgets, 3, "feature/three", "feature/two"),
            scene.pull_request(&widgets, 4, "feature/four", "feature/three"),
            scene.pull_request(&widgets, 5, "feature/beside", "feature/two"),
            scene.pull_request(&widgets, 6, "feature/elsewhere", DEFAULT_BRANCH),
        ])),
        scene.at(0),
    );

    assert_eq!(
        Outline(desk.inbox()).to_string(),
        "\
Sessions: current at 2026-11-30T09:00:00Z
Example: current at 2026-11-30T09:00:00Z
acme/widgets (project:widgets)
  feature/two | worktree /work/widgets/feature/two | branch feature/two onto feature/one | pr #2 | stack 2/5
    change 1 | branch feature/one onto main | pr #1 | stack 1/5
    change 3 | branch feature/three onto feature/two | pr #3 | stack 3/5
      change 4 | branch feature/four onto feature/three | pr #4 | stack 4/5
    change 5 | branch feature/beside onto feature/two | pr #5 | stack 5/5
  change 6 | branch feature/elsewhere onto main | pr #6
"
    );
}

#[test]
fn a_row_under_another_is_the_row_of_the_branch_of_the_stack_that_it_names() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut desk = Scene::desk();
    let of_a_session = StatedRow {
        attachments: [
            vec![Attachment::Session {
                id: SessionId::from("a1b2c3d4"),
                name: "widgets/one".to_owned(),
            }],
            scene.worktree(&widgets, "feature/one").attachments,
        ]
        .concat(),
        ..scene.worktree(&widgets, "feature/one")
    };
    let started_by_it = StatedRow {
        parent: Some(of_a_session.id.clone()),
        attachments: vec![Attachment::Branch {
            change: scene.change(&widgets, "feature/two"),
            base: Some(BranchName::new("feature/one").unwrap()),
        }],
        ..StatedRow::new(RowId::new("worktree:agent"), "an agent")
    };
    let a_note = StatedRow {
        parent: Some(of_a_session.id.clone()),
        ..StatedRow::new(RowId::new("note:1"), "a note")
    };

    desk.state(
        &Scene::sessions(),
        scene.rows(0, vec![a_note, started_by_it, of_a_session]),
        scene.at(0),
    );
    desk.handle(
        Input::Delivered(scene.delivery(vec![scene.pull_request(
            &widgets,
            1,
            "feature/one",
            DEFAULT_BRANCH,
        )])),
        scene.at(0),
    );

    assert_eq!(
        Outline(desk.inbox()).to_string(),
        "\
Sessions: current at 2026-11-30T09:00:00Z
Example: current at 2026-11-30T09:00:00Z
acme/widgets (project:widgets)
  feature/one | session widgets/one (a1b2c3d4) | worktree /work/widgets/feature/one | branch feature/one onto main | pr #1 | stack 1/2
    an agent | branch feature/two onto feature/one | stack 2/2
    a note
"
    );
}

#[test]
fn an_item_is_in_its_folders_and_a_row_under_it_is_where_the_item_is() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut desk = Scene::desk();
    let in_folders = |branch: &str, folders: &[&str]| StatedRow {
        folders: folders.iter().map(ToString::to_string).collect(),
        full_title: Some(format!("widgets/{}/{branch}", folders.join("/"))),
        ..scene.worktree(&widgets, branch)
    };
    let main = in_folders("main", &["0.19"]);
    let login = in_folders("login", &["0.19"]);
    let from_another_folder = StatedRow {
        parent: Some(login.id.clone()),
        ..in_folders("spike", &["0.20"])
    };
    let deeper = in_folders("fix", &["releases", "0.18"]);

    desk.state(
        &Scene::sessions(),
        scene.rows(0, vec![main, login, from_another_folder, deeper]),
        scene.at(0),
    );
    desk.handle(
        Input::Delivered(scene.delivery(vec![
            scene.pull_request(&widgets, 1, "login", "main"),
            scene.pull_request(&widgets, 2, "elsewhere", "main"),
        ])),
        scene.at(0),
    );

    let listed: Vec<String> = Outline(desk.inbox())
        .to_string()
        .lines()
        .skip(3)
        .map(|line| line.split(" | ").next().unwrap_or_default().to_owned())
        .collect();
    assert_eq!(
        listed,
        [
            "  0.19/ main = widgets/0.19/main",
            "  0.19/ login = widgets/0.19/login",
            "    0.20/spike = widgets/0.20/spike",
            "  releases/ 0.18/ fix = widgets/releases/0.18/fix",
            "  change 2",
        ]
    );
}

#[test]
fn a_branch_of_a_stack_is_listed_once_under_an_item_however_deep_the_row_is_that_names_it() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut desk = Scene::desk();
    let under = |parent: &StatedRow, branch: &str| StatedRow {
        parent: Some(parent.id.clone()),
        ..scene.worktree(&widgets, branch)
    };
    let one = scene.worktree(&widgets, "feature/one");
    let two = under(&one, "feature/two");
    let three = under(&two, "feature/three");
    let spike = under(&one, "spike");
    let four = under(&spike, "feature/four");
    let four_again = StatedRow {
        id: RowId::new("worktree:/work/again"),
        title: "again".to_owned(),
        ..under(&two, "feature/four")
    };

    desk.state(
        &Scene::sessions(),
        scene.rows(0, vec![one, two, three, spike, four, four_again]),
        scene.at(0),
    );
    desk.handle(
        Input::Delivered(scene.delivery(vec![
            scene.pull_request(&widgets, 1, "feature/one", DEFAULT_BRANCH),
            scene.pull_request(&widgets, 2, "feature/two", "feature/one"),
            scene.pull_request(&widgets, 3, "feature/three", "feature/two"),
            scene.pull_request(&widgets, 4, "feature/four", "feature/three"),
        ])),
        scene.at(0),
    );

    let listed: Vec<String> = Outline(desk.inbox())
        .to_string()
        .lines()
        .skip(3)
        .map(|line| line.split(" | ").next().unwrap_or_default().to_owned())
        .collect();
    assert_eq!(
        listed,
        [
            "  feature/one",
            "    feature/two",
            "      feature/three",
            "        again",
            "          feature/four",
            "    spike",
        ]
    );
}

#[test]
fn a_row_that_is_moved_into_a_stack_says_what_the_lines_above_it_there_do_not() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut desk = Scene::desk();
    let in_folder = |branch: &str, folder: &str| StatedRow {
        folders: vec![folder.to_owned()],
        full_title: Some(format!("widgets/{folder}/{branch}")),
        ..scene.worktree(&widgets, branch)
    };
    let under = |parent: &StatedRow, row: StatedRow| StatedRow {
        parent: Some(parent.id.clone()),
        ..row
    };
    let login = in_folder("login", "0.20");
    let spike = under(&login, in_folder("spike", "0.19"));
    let form = under(&spike, in_folder("form", "0.19"));
    let form_again = StatedRow {
        id: RowId::new("worktree:/work/again"),
        title: "again".to_owned(),
        full_title: Some("widgets/0.20/again".to_owned()),
        ..under(&spike, in_folder("form", "0.20"))
    };
    let inside_form = StatedRow {
        folders: vec!["0.19".to_owned(), "form".to_owned()],
        ..under(&form, in_folder("notes", "0.19"))
    };

    desk.state(
        &Scene::sessions(),
        scene.rows(0, vec![login, spike, form, form_again, inside_form]),
        scene.at(0),
    );
    desk.handle(
        Input::Delivered(scene.delivery(vec![
            scene.pull_request(&widgets, 1, "login", DEFAULT_BRANCH),
            scene.pull_request(&widgets, 2, "form", "login"),
        ])),
        scene.at(0),
    );

    let listed: Vec<String> = Outline(desk.inbox())
        .to_string()
        .lines()
        .skip(3)
        .map(|line| line.split(" = ").next().unwrap_or_default().to_owned())
        .collect();
    assert_eq!(
        listed,
        [
            "  0.20/ login",
            "    0.19/form",
            "      notes",
            "      0.20/again",
            "    0.19/spike",
        ]
    );
}

#[test]
fn the_place_in_a_stack_is_the_forge_s_where_the_forge_keeps_the_stack() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut desk = Scene::desk();
    let kept = |position| {
        Some(ForgeStack {
            id: "stack-7".to_owned(),
            position,
            size: 3,
        })
    };
    let first_of_three = PullRequestSummary {
        stack: kept(1),
        ..scene.pull_request(&widgets, 1, "feature/one", DEFAULT_BRANCH)
    };
    let second_of_three = PullRequestSummary {
        stack: kept(2),
        ..scene.pull_request(&widgets, 2, "feature/two", "feature/one")
    };

    desk.state(
        &Scene::sessions(),
        scene.rows(0, vec![scene.worktree(&widgets, "feature/one")]),
        scene.at(0),
    );
    desk.handle(
        Input::Delivered(scene.delivery(vec![first_of_three, second_of_three])),
        scene.at(0),
    );

    assert_eq!(
        Outline(desk.inbox()).to_string(),
        "\
Sessions: current at 2026-11-30T09:00:00Z
Example: current at 2026-11-30T09:00:00Z
acme/widgets (project:widgets)
  feature/one | worktree /work/widgets/feature/one | branch feature/one onto main | pr #1 | stack 1/3 of stack-7
    change 2 | branch feature/two onto feature/one | pr #2 | stack 2/3 of stack-7
",
        "the third of the stack concerns nobody here, and the forge still counts it"
    );
}

#[test]
fn a_branch_that_is_in_no_stack_has_no_place_in_one() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut desk = Scene::desk();

    desk.state(
        &Scene::sessions(),
        scene.rows(
            0,
            vec![
                scene.worktree(&widgets, DEFAULT_BRANCH),
                scene.worktree(&widgets, "feature/one"),
            ],
        ),
        scene.at(0),
    );
    desk.handle(
        Input::Delivered(scene.delivery(vec![scene.pull_request(
            &widgets,
            1,
            "feature/one",
            DEFAULT_BRANCH,
        )])),
        scene.at(0),
    );

    let places = desk
        .inbox()
        .rows()
        .flat_map(|row| &row.attachments)
        .filter(|attachment| matches!(attachment, Attachment::Stack(_)))
        .count();
    assert_eq!(places, 0);
}

#[test]
fn nothing_is_stacked_on_a_branch_whose_base_is_not_known() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut desk = Scene::desk();
    let mut started_from_scratch = scene.worktree(&widgets, "feature/on-scratch");
    started_from_scratch.attachments[1] = Attachment::Branch {
        change: scene.change(&widgets, "feature/on-scratch"),
        base: Some(BranchName::new("scratch").unwrap()),
    };

    desk.state(
        &Scene::sessions(),
        scene.rows(
            0,
            vec![
                scene.worktree(&widgets, DEFAULT_BRANCH),
                scene.worktree(&widgets, "feature/one"),
                scene.worktree(&widgets, "scratch"),
                started_from_scratch,
            ],
        ),
        scene.at(0),
    );
    desk.handle(
        Input::Delivered(scene.delivery(vec![scene.pull_request(
            &widgets,
            1,
            "feature/one",
            DEFAULT_BRANCH,
        )])),
        scene.at(0),
    );

    assert_eq!(
        Outline(desk.inbox()).to_string(),
        "\
Sessions: current at 2026-11-30T09:00:00Z
Example: current at 2026-11-30T09:00:00Z
acme/widgets (project:widgets)
  main | worktree /work/widgets/main | branch main
  feature/one | worktree /work/widgets/feature/one | branch feature/one onto main | pr #1
  scratch | worktree /work/widgets/scratch | branch scratch
  feature/on-scratch | worktree /work/widgets/feature/on-scratch | branch feature/on-scratch onto scratch
"
    );
}

#[test]
fn a_row_whose_parent_nobody_states_or_leads_back_to_it_is_listed_in_its_group() {
    let scene = Scene::new();
    let mut desk = Scene::desk();
    let under = |id: &str, parent: &str| StatedRow {
        parent: Some(RowId::new(parent)),
        ..StatedRow::new(RowId::new(id), id)
    };

    desk.state(
        &Scene::sessions(),
        scene.rows(
            0,
            vec![
                under("one", "two"),
                under("two", "one"),
                under("orphan", "nobody"),
                under("child", "orphan"),
            ],
        ),
        scene.at(0),
    );

    assert_eq!(
        Outline(desk.inbox()).to_string(),
        "\
Sessions: current at 2026-11-30T09:00:00Z
Example: waiting
no title ()
  one
  two
  orphan
    child
"
    );
}

#[test]
fn of_two_rows_with_one_name_the_one_stated_first_is_the_row() {
    let scene = Scene::new();
    let mut desk = Scene::desk();

    desk.state(
        &Scene::sessions(),
        scene.rows(
            0,
            vec![
                StatedRow::new(RowId::new("note:1"), "the first"),
                StatedRow::new(RowId::new("note:1"), "the second"),
            ],
        ),
        scene.at(0),
    );

    let titles: Vec<&str> = desk.inbox().rows().map(|row| row.title.as_str()).collect();
    assert_eq!(titles, ["the first"]);
}

#[test]
fn a_pull_request_from_a_fork_is_not_attached_and_of_two_from_one_branch_the_lowest_number_is() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut desk = Scene::desk();
    let same_branch_in_a_fork = PullRequestSummary {
        from_fork: true,
        concern: Some(Concern::AsksMyReview),
        ..scene.pull_request(&widgets, 2, "feature/one", DEFAULT_BRANCH)
    };
    desk.state(
        &Scene::sessions(),
        scene.rows(0, vec![scene.worktree(&widgets, "feature/one")]),
        scene.at(0),
    );

    desk.handle(
        Input::Delivered(scene.delivery(vec![
            same_branch_in_a_fork,
            scene.pull_request(&widgets, 8, "feature/one", "release"),
            scene.pull_request(&widgets, 4, "feature/one", DEFAULT_BRANCH),
        ])),
        scene.at(0),
    );

    assert_eq!(
        Outline(desk.inbox()).to_string(),
        "\
Sessions: current at 2026-11-30T09:00:00Z
Example: current at 2026-11-30T09:00:00Z
acme/widgets (project:widgets)
  feature/one | worktree /work/widgets/feature/one | branch feature/one onto main | pr #4
"
    );
}

#[test]
fn a_cycle_of_branches_is_cut_at_the_one_that_sorts_first() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut desk = Scene::desk();
    desk.state(
        &Scene::sessions(),
        scene.rows(0, vec![scene.worktree(&widgets, "feature/a")]),
        scene.at(0),
    );

    desk.handle(
        Input::Delivered(scene.delivery(vec![
            scene.pull_request(&widgets, 2, "feature/b", "feature/a"),
            scene.pull_request(&widgets, 1, "feature/a", "feature/c"),
            scene.pull_request(&widgets, 3, "feature/c", "feature/b"),
        ])),
        scene.at(0),
    );

    assert_eq!(
        Outline(desk.inbox()).to_string(),
        "\
Sessions: current at 2026-11-30T09:00:00Z
Example: current at 2026-11-30T09:00:00Z
acme/widgets (project:widgets)
  feature/a | worktree /work/widgets/feature/a | branch feature/a onto feature/c | pr #1 | stack 1/3
    change 2 | branch feature/b onto feature/a | pr #2 | stack 2/3
      change 3 | branch feature/c onto feature/b | pr #3 | stack 3/3
"
    );
}

#[test]
fn a_checkout_that_goes_while_its_pull_request_stays_leaves_its_change_in_the_stack_of_another() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut desk = Scene::desk();
    desk.state(
        &Scene::sessions(),
        scene.rows(
            0,
            vec![
                scene.worktree(&widgets, "feature/one"),
                scene.worktree(&widgets, "feature/two"),
            ],
        ),
        scene.at(0),
    );
    desk.handle(
        Input::Delivered(scene.delivery(vec![
            scene.pull_request(&widgets, 1, "feature/one", DEFAULT_BRANCH),
            scene.pull_request(&widgets, 2, "feature/two", "feature/one"),
        ])),
        scene.at(0),
    );

    let removed = desk.state(
        &Scene::sessions(),
        scene.rows(1, vec![scene.worktree(&widgets, "feature/two")]),
        scene.at(1),
    );

    assert_eq!(removed, [], "the change is still known: its forge has it");
    assert_eq!(
        Outline(desk.inbox()).to_string(),
        "\
Sessions: current at 2026-11-30T09:01:00Z
Example: current at 2026-11-30T09:00:00Z
acme/widgets (project:widgets)
  feature/two | worktree /work/widgets/feature/two | branch feature/two onto feature/one | pr #2 | stack 2/2
    change 1 | branch feature/one onto main | pr #1 | stack 1/2
"
    );
}

#[test]
fn of_the_changes_with_no_checkout_in_one_stack_the_one_nearest_to_the_root_gets_the_item() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut desk = Scene::desk();

    desk.handle(
        Input::Delivered(scene.delivery(vec![
            scene.pull_request(&widgets, 3, "feature/three", "feature/one"),
            scene.pull_request(&widgets, 2, "feature/two", "feature/one"),
            scene.pull_request(&widgets, 1, "feature/one", DEFAULT_BRANCH),
        ])),
        scene.at(0),
    );

    assert_eq!(
        Outline(desk.inbox()).to_string(),
        "\
Sessions: waiting
Example: current at 2026-11-30T09:00:00Z
acme/widgets (repository:example.com/acme/widgets)
  change 1 | branch feature/one onto main | pr #1 | stack 1/3
    change 2 | branch feature/two onto feature/one | pr #2 | stack 2/3
    change 3 | branch feature/three onto feature/one | pr #3 | stack 3/3
"
    );
}

#[test]
fn a_change_in_the_stack_of_an_item_gets_no_item_and_one_beside_that_stack_does() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut desk = Scene::desk();
    desk.state(
        &Scene::sessions(),
        scene.rows(0, vec![scene.worktree(&widgets, "feature/two")]),
        scene.at(0),
    );

    desk.handle(
        Input::Delivered(scene.delivery(vec![
            scene.pull_request(&widgets, 1, "feature/one", DEFAULT_BRANCH),
            scene.pull_request(&widgets, 2, "feature/two", "feature/one"),
            scene.pull_request(&widgets, 3, "feature/three", "feature/one"),
        ])),
        scene.at(0),
    );

    assert_eq!(
        Outline(desk.inbox()).to_string(),
        "\
Sessions: current at 2026-11-30T09:00:00Z
Example: current at 2026-11-30T09:00:00Z
acme/widgets (project:widgets)
  feature/two | worktree /work/widgets/feature/two | branch feature/two onto feature/one | pr #2 | stack 2/3
    change 1 | branch feature/one onto main | pr #1 | stack 1/3
  change 3 | branch feature/three onto feature/one | pr #3 | stack 3/3
    change 1 | branch feature/one onto main | pr #1 | stack 1/3
",
        "the change below both is listed in the stack of each, and has no item"
    );
}

#[test]
fn no_two_rows_have_one_name_also_where_a_change_is_listed_in_two_stacks() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut desk = Scene::desk();
    desk.state(
        &Scene::sessions(),
        scene.rows(0, vec![scene.worktree(&widgets, "feature/two")]),
        scene.at(0),
    );
    desk.handle(
        Input::Delivered(scene.delivery(vec![
            scene.pull_request(&widgets, 1, "feature/one", DEFAULT_BRANCH),
            scene.pull_request(&widgets, 2, "feature/two", "feature/one"),
            scene.pull_request(&widgets, 3, "feature/three", "feature/one"),
        ])),
        scene.at(0),
    );

    let names: Vec<&str> = desk.inbox().rows().map(|row| row.id.as_str()).collect();

    assert_eq!(
        names,
        [
            "worktree:/work/widgets/feature/two",
            "worktree:/work/widgets/feature/two/feature/one",
            "change:example.com/acme/widgets:feature/three",
            "change:example.com/acme/widgets:feature/three/feature/one",
        ]
    );
}

#[test]
fn a_pull_request_that_is_merged_leaves_its_row_and_one_with_no_checkout_takes_its_item() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut desk = Scene::desk();
    desk.state(
        &Scene::sessions(),
        scene.rows(0, vec![scene.worktree(&widgets, "feature/one")]),
        scene.at(0),
    );
    desk.handle(
        Input::Delivered(scene.delivery(vec![
            scene.pull_request(&widgets, 1, "feature/one", DEFAULT_BRANCH),
            scene.pull_request(&widgets, 2, "feature/two", DEFAULT_BRANCH),
        ])),
        scene.at(1),
    );

    desk.handle(Input::Delivered(scene.delivery(Vec::new())), scene.at(2));

    assert_eq!(
        Outline(desk.inbox()).to_string(),
        "\
Sessions: current at 2026-11-30T09:00:00Z
Example: current at 2026-11-30T09:02:00Z
acme/widgets (project:widgets)
  feature/one | worktree /work/widgets/feature/one | branch feature/one
"
    );
}

#[test]
fn a_row_names_the_pull_request_that_merged_its_branch_and_whether_it_is_at_that_commit() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let at_commit = |branch: &str, commit: &str| StatedRow {
        head: Some(LocalHead {
            commit: CommitId::new(commit).unwrap(),
            at: scene.at(0),
            source: FetchSource {
                address: "/work/widgets/.git".into(),
                head_ref: format!("refs/heads/{branch}"),
            },
        }),
        ..scene.worktree(&widgets, branch)
    };
    let worked_on = "2222222222222222222222222222222222222222";
    let mut desk = Scene::desk();
    desk.state(
        &Scene::sessions(),
        scene.rows(
            0,
            vec![
                at_commit("merged", HEAD),
                at_commit("worked-on", worked_on),
                at_commit("reopened", HEAD),
                at_commit("of-a-colleague", HEAD),
                at_commit("given-up", HEAD),
                at_commit("merged-again", HEAD),
            ],
        ),
        scene.at(0),
    );
    desk.handle(
        Input::Delivered(scene.delivery(vec![scene.pull_request(
            &widgets,
            4,
            "reopened",
            DEFAULT_BRANCH,
        )])),
        scene.at(1),
    );

    let merged = |number: u64, branch: &str| MergedBranch {
        change: scene.change(&widgets, branch),
        pull_requests: vec![MergedPullRequest {
            number: PullRequestNumber::new(number).unwrap(),
            head: CommitId::new(HEAD).unwrap(),
            at: scene.at(1),
            details: None,
        }],
        unmerged: None,
    };
    let next_to = |unmerged, merged| MergedBranch {
        unmerged: Some(unmerged),
        ..merged
    };
    let unmerged = |number, state| Unmerged {
        number: PullRequestNumber::new(number).unwrap(),
        state,
        title: "try again".into(),
        base: BranchName::new(DEFAULT_BRANCH).unwrap(),
        url: "https://example.com/acme/widgets/pull".into(),
    };
    let closed = |number| unmerged(number, UnmergedState::Closed);
    let mut merged_again = next_to(closed(8), merged(7, "merged-again"));
    merged_again.pull_requests.push(MergedPullRequest {
        number: PullRequestNumber::new(9).unwrap(),
        head: CommitId::new(worked_on).unwrap(),
        at: scene.at(1),
        details: None,
    });
    let found = MergesFound {
        host: Scene::host(),
        branches: vec![
            merged(1, "merged"),
            merged(2, "worked-on"),
            merged(3, "reopened"),
            next_to(
                unmerged(8, UnmergedState::Open),
                merged(5, "of-a-colleague"),
            ),
            next_to(closed(7), merged(6, "given-up")),
            merged_again,
        ],
    };
    desk.handle(Input::MergesFound(found), scene.at(2));

    assert_eq!(
        merges_in(desk.inbox()),
        [
            ("merged", 1, CheckoutAt::MergedCommit),
            ("worked-on", 2, CheckoutAt::AnotherCommit),
            ("merged-again", 9, CheckoutAt::MergedCommit),
        ],
        "the others have an open one, or a newer one that was closed"
    );
    let not_merged: Vec<(&str, u64, UnmergedState)> = desk
        .inbox()
        .rows()
        .flat_map(|row| row.attachments.iter().map(|it| (row.title.as_str(), it)))
        .filter_map(|(title, attachment)| match attachment {
            Attachment::UnmergedPullRequest { unmerged, .. } => {
                Some((title, unmerged.number.get(), unmerged.state))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        not_merged,
        [
            ("of-a-colleague", 8, UnmergedState::Open),
            ("given-up", 7, UnmergedState::Closed),
        ],
        "and those rows name that one"
    );

    let closed_since = MergesFound {
        host: Scene::host(),
        branches: vec![next_to(closed(4), merged(5, "of-a-colleague"))],
    };
    desk.handle(Input::MergesFound(closed_since), scene.at(3));
    assert!(merges_in(desk.inbox()).contains(&("of-a-colleague", 5, CheckoutAt::MergedCommit)));
}

/// The title of each row whose branch was merged, with the pull request and where its checkout is.
fn merges_in(inbox: &Inbox) -> Vec<(&str, u64, CheckoutAt)> {
    inbox
        .rows()
        .flat_map(|row| {
            let numbers = row.attachments.iter().filter_map(|it| match it {
                Attachment::MergedPullRequest {
                    number, checkout, ..
                } => Some((number.get(), *checkout)),
                _ => None,
            });
            numbers.map(|(number, checkout)| (row.title.as_str(), number, checkout))
        })
        .collect()
}

#[test]
fn the_inbox_is_another_one_only_when_what_it_heard_changes_what_it_shows() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let review = Review::new(ReviewConfig::new([(Scene::host(), "Example".to_owned())]));
    let mut inbox = InboxProjection::new(
        [(Scene::sessions(), "Sessions".to_owned())],
        review.changes(),
    );
    assert_eq!(
        inbox.settle(review.changes()).inbox,
        None,
        "nothing was said"
    );

    inbox.stated(
        &Scene::sessions(),
        scene.rows(0, vec![scene.worktree(&widgets, "feature/one")]),
    );
    let stated = inbox.settle(review.changes()).inbox.cloned();
    assert_eq!(stated.as_ref(), Some(inbox.inbox()));

    inbox.heard(&ReviewEvent::ChangeAppeared {
        change: scene.change(&widgets, "feature/elsewhere"),
        known: KnownSince::ThisRun,
    });
    assert_eq!(
        inbox.settle(review.changes()).inbox,
        None,
        "review holds no such change, so no item shows anything of it"
    );
}

#[test]
fn a_forge_that_stops_answering_says_why_and_keeps_what_it_said_last() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut desk = Scene::desk();
    let delivery = scene.delivery(vec![scene.pull_request(
        &widgets,
        1,
        "feature/one",
        DEFAULT_BRANCH,
    )]);
    desk.state(
        &Scene::sessions(),
        scene.rows(0, vec![scene.worktree(&widgets, "feature/one")]),
        scene.at(0),
    );
    desk.handle(Input::Delivered(delivery.clone()), scene.at(2));

    let unreachable = Input::FeedFailed {
        host: Scene::host(),
        error: FeedError::Unreachable {
            reason: "connection refused".into(),
        },
    };
    desk.handle(unreachable.clone(), scene.at(3));
    desk.handle(unreachable, scene.at(4));
    assert_eq!(
        Outline(desk.inbox()).to_string(),
        "\
Sessions: current at 2026-11-30T09:00:00Z
Example: old since 2026-11-30T09:03:00Z: the forge cannot be reached: connection refused
acme/widgets (project:widgets)
  feature/one | worktree /work/widgets/feature/one | branch feature/one onto main | pr #1
"
    );

    desk.handle(Input::Delivered(delivery), scene.at(5));
    assert_eq!(
        desk.inbox().sources[1].status,
        SourceStatus::Current { at: scene.at(5) }
    );
}

#[test]
fn a_forge_that_fails_before_it_ever_answered_says_why_on_an_empty_inbox() {
    let scene = Scene::new();
    let mut desk = Scene::desk();

    desk.handle(
        Input::FeedFailed {
            host: Scene::host(),
            error: FeedError::NotSignedIn,
        },
        scene.at(1),
    );

    assert_eq!(
        Outline(desk.inbox()).to_string(),
        "\
Sessions: waiting
Example: old since 2026-11-30T09:01:00Z: not signed in to the forge
"
    );
}

#[test]
fn a_delivery_replaces_the_whole_of_its_forge_and_leaves_another_forge_alone() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let gadgets = scene.gadgets();
    let tools: Repository = "elsewhere.org/acme/tools".parse().unwrap();
    let elsewhere = ForgeHost::of(&tools);
    let mut desk = Desk::new(
        [(Scene::sessions(), "Sessions".to_owned())],
        [
            (Scene::host(), "Example".to_owned()),
            (elsewhere.clone(), "Elsewhere".to_owned()),
        ],
    );
    desk.state(
        &Scene::sessions(),
        scene.rows(
            0,
            vec![
                scene.worktree(&widgets, "feature/widget"),
                scene.worktree(&gadgets, "feature/gadget"),
                scene.worktree(&tools, "feature/tool"),
            ],
        ),
        scene.at(0),
    );
    desk.handle(
        Input::Delivered(scene.delivery(vec![
            scene.pull_request(&widgets, 1, "feature/widget", DEFAULT_BRANCH),
            scene.pull_request(&gadgets, 1, "feature/gadget", DEFAULT_BRANCH),
        ])),
        scene.at(0),
    );
    desk.handle(
        Input::Delivered(Delivery {
            host: elsewhere,
            pull_requests: vec![scene.pull_request(&tools, 1, "feature/tool", DEFAULT_BRANCH)],
        }),
        scene.at(1),
    );

    desk.handle(
        Input::Delivered(scene.delivery(vec![scene.pull_request(
            &widgets,
            1,
            "feature/widget",
            DEFAULT_BRANCH,
        )])),
        scene.at(2),
    );

    assert_eq!(
        Outline(desk.inbox()).to_string(),
        "\
Sessions: current at 2026-11-30T09:00:00Z
Elsewhere: current at 2026-11-30T09:01:00Z
Example: current at 2026-11-30T09:02:00Z
acme/gadgets (project:gadgets)
  feature/gadget | worktree /work/gadgets/feature/gadget | branch feature/gadget
acme/tools (project:tools)
  feature/tool | worktree /work/tools/feature/tool | branch feature/tool onto main | pr #1
acme/widgets (project:widgets)
  feature/widget | worktree /work/widgets/feature/widget | branch feature/widget onto main | pr #1
"
    );
}

#[test]
fn a_forge_delivers_its_own_repositories_and_a_host_without_a_forge_delivers_nothing() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let tools: Repository = "elsewhere.org/acme/tools".parse().unwrap();
    let mut desk = Scene::desk();
    desk.state(
        &Scene::sessions(),
        scene.rows(0, vec![scene.worktree(&tools, "feature/tool")]),
        scene.at(0),
    );

    let before = desk.inbox().clone();
    desk.handle(
        Input::Delivered(Delivery {
            host: ForgeHost::of(&tools),
            pull_requests: vec![scene.pull_request(&tools, 1, "feature/tool", DEFAULT_BRANCH)],
        }),
        scene.at(0),
    );
    assert_eq!(*desk.inbox(), before);

    desk.handle(
        Input::Delivered(scene.delivery(vec![
            scene.pull_request(&widgets, 1, "feature/widget", DEFAULT_BRANCH),
            scene.pull_request(&tools, 1, "feature/tool", DEFAULT_BRANCH),
        ])),
        scene.at(1),
    );
    assert_eq!(
        Outline(desk.inbox()).to_string(),
        "\
Sessions: current at 2026-11-30T09:00:00Z
Example: current at 2026-11-30T09:01:00Z
acme/tools (project:tools)
  feature/tool | worktree /work/tools/feature/tool | branch feature/tool
acme/widgets (repository:example.com/acme/widgets)
  change 1 | branch feature/widget onto main | pr #1
",
        "the pull request of a repository on another host is none of this forge's"
    );
}

#[test]
fn a_change_with_no_checkout_is_in_the_project_and_not_in_a_configured_one_of_the_same_repository()
{
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut desk = Scene::desk();
    let in_group = |id: GroupId, branch: &str| StatedRow {
        group: Some(StatedGroup { id, title: None }),
        ..scene.worktree(&widgets, branch)
    };
    let rows = vec![
        in_group(GroupId::of_configured_project("widgets"), "feature/one"),
        in_group(GroupId::new("project:widgets"), "feature/two"),
    ];
    desk.state(&Scene::sessions(), scene.rows(0, rows), scene.at(0));

    desk.handle(
        Input::Delivered(scene.delivery(vec![scene.pull_request(
            &widgets,
            1,
            "feature/three",
            DEFAULT_BRANCH,
        )])),
        scene.at(1),
    );

    let groups = desk.inbox().groups.iter();
    let listed: Vec<_> = groups.map(|it| (it.id.as_str(), it.rows.len())).collect();
    assert_eq!(
        listed,
        [("configured-project:widgets", 1), ("project:widgets", 2)]
    );
}

#[test]
fn a_group_that_a_source_states_is_there_with_no_row_until_it_is_not_stated_any_more() {
    let scene = Scene::new();
    let mut desk = Scene::desk();
    let project = StatedGroup {
        id: GroupId::new("project:gadgets"),
        title: Some("gadgets".to_owned()),
    };
    let in_it = StatedRow {
        group: Some(project.clone()),
        ..StatedRow::new(RowId::new("workspace:one"), "one")
    };
    let mut state = |minutes, groups, rows| {
        let stated = RowsStated {
            groups,
            ..scene.rows(minutes, rows)
        };
        desk.state(&Scene::sessions(), stated, scene.at(minutes));
        let groups = desk.inbox().groups.iter();
        let listed = groups.map(|it| (it.id.as_str().to_owned(), it.rows.len()));
        listed.collect::<Vec<_>>()
    };

    let named = |rows| vec![("project:gadgets".to_owned(), rows)];
    assert_eq!(state(0, vec![project.clone()], Vec::new()), named(0));
    assert_eq!(state(1, vec![project], vec![in_it]), named(1));
    assert_eq!(state(2, Vec::new(), Vec::new()), []);
}
