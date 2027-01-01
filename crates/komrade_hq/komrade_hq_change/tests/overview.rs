//! The overview of a change, with plain calls: what it shows of what the stream says, and where I am in it.

use chrono::TimeDelta;
use komrade_control_api::{Change, Revision, RunId, Snapshot, StreamMessage};
use komrade_hq_change::overview::{
    Age, ChecksAre, ChecksSaid, Did, Notice, OverviewCommand, OverviewView, Part, Passed, Place,
    Row, StackLine, words,
};
use komrade_hq_change::prose::WebPage;
use komrade_hq_change::{
    ChangeCommand, ChangeEvent, ChangeInput, ChangeMessage, ChangeOptions, ChangeState,
    OverviewLayout, Subject, fixtures,
};
use komrade_hq_shell::{ChangeRef, FilePath, Focus, RowId, SelectedBy};
use komrade_review_api::{
    ChangeContent, ChangeSummary, Check, CheckState, Checks, Concern, ContentChange, ContentNow,
    ContentState, ForgeError, ForgeVerdict, Happened, HeadChecks, HeadsNow, ItemText, LastSaid,
    LongText, Opened, PullRequest, PullRequestContent, ReadContent, Shown, StackPlace,
    StackedChange, StackedPullRequest, Timeline, TimelineEntry, Timestamp, WhyNotRead,
};

const HEAD: &str = "1111111111111111111111111111111111111111";
const NEXT_HEAD: &str = "2222222222222222222222222222222222222222";
const PAGE: &str = "https://example.com/acme/gadgets/pull/105";

fn nine() -> Timestamp {
    "2026-12-30T09:00:00Z".parse().expect("a moment")
}

fn change() -> ChangeRef {
    fixtures::changes().remove(0).change
}

fn text(text: &str) -> LongText {
    LongText {
        text: ItemText::new(text),
        shown: Shown::Whole,
    }
}

fn summary(head: &str) -> ChangeSummary {
    ChangeSummary {
        base: Some("operations".into()),
        pull_request: Some(PullRequest {
            number: 105,
            code: None,
            title: "feat(orders): orders".into(),
            author: "mira".into(),
            draft: false,
            head_commit: head.into(),
            // The forge's own count, with a run of before in it.
            checks: Some(Checks {
                passed: 2,
                failed: 9,
                running: 1,
            }),
            updated_at: nine(),
            url: PAGE.into(),
            concern: Some(Concern::AsksMyReview),
        }),
        stack: Some(StackPlace {
            position: 2,
            size: 4,
            id: None,
        }),
        stack_changes: ["operations", &change().branch, "poll", "mount"]
            .map(|branch| StackedChange {
                branch: branch.into(),
                pull_request: (branch != "mount").then(|| StackedPullRequest {
                    number: 105,
                    title: format!("feat: {branch}"),
                    draft: false,
                    checks: Some(Checks::default()),
                }),
            })
            .into(),
        forge: None,
    }
}

fn check(name: &str, state: CheckState) -> Check {
    Check {
        name: name.into(),
        state,
        url: Some(format!("https://example.com/checks/{name}")),
    }
}

fn entry(by: &str, what: Happened) -> TimelineEntry {
    TimelineEntry {
        by: Some(by.into()),
        at: nine(),
        what,
    }
}

fn commit(id: &str) -> Happened {
    Happened::Commit {
        commit: id.repeat(40),
        title: text("Take a parcel once"),
    }
}

fn comment(number: u32) -> Happened {
    Happened::Comment {
        text: text("Why? See #107."),
        url: format!("{PAGE}#comment-{number}"),
    }
}

fn said() -> ReadContent {
    ReadContent {
        at: nine(),
        head_commit: HEAD.into(),
        opened: Opened {
            by: Some("mira".into()),
            at: nine() - TimeDelta::days(3),
        },
        description: text("It **stops**."),
        checks: HeadChecks::Known {
            checks: vec![
                check("docs", CheckState::Passed),
                check("lint", CheckState::Running),
                check("test", CheckState::Failed),
                check("fmt", CheckState::Passed),
            ],
            left_out: 0,
        },
        timeline: Timeline {
            entries: vec![
                entry("mira", commit("a")),
                entry("mira", commit("b")),
                entry("lin", comment(1)),
                entry("mira", commit("c")),
            ],
            left_out: 0,
        },
    }
}

/// The state at the change, of which the stream says `summary` and `content`.
struct Stage {
    state: ChangeState,
    revision: Revision,
}

impl Stage {
    fn new(summary: ChangeSummary, content: PullRequestContent) -> Self {
        let mut stage = Self::silent();
        stage.hear(StreamMessage::Snapshot(Snapshot {
            run: RunId::from_random_bits(1),
            revision: stage.revision,
            state: ChangeContent {
                summary,
                content,
                ..ChangeContent::default()
            },
        }));
        stage
    }

    /// The stream said nothing yet.
    fn silent() -> Self {
        let mut state = ChangeState::new();
        state.handle(ChangeInput::Show {
            subject: Subject::one(RowId::new("worktree:orders"), change()),
            by: SelectedBy::Me,
        });
        state.handle(ChangeInput::Command(ChangeCommand::ToggleOverview));
        Self {
            state,
            revision: Revision::INITIAL,
        }
    }

    fn read() -> Self {
        Self::new(
            summary(HEAD),
            PullRequestContent {
                state: ContentState::Read,
                last: Some(said()),
            },
        )
    }

    fn hear(&mut self, message: ChangeMessage) {
        self.state.handle(ChangeInput::Content {
            change: change(),
            message: Box::new(message),
        });
    }

    fn says(&mut self, change: ContentChange) {
        self.revision = self.revision.next();
        self.hear(StreamMessage::Change(Change {
            revision: self.revision,
            change,
        }));
    }

    fn now(&mut self, state: ContentState, last: LastSaid) {
        self.says(ContentChange::ContentChanged(Box::new(ContentNow {
            state,
            last,
        })));
    }

    fn view(&self) -> OverviewView {
        self.state.overview().expect("I am at a change")
    }

    /// What `key` does while the keys are in Changes: the overview is asked first.
    fn press(&mut self, key: &str) -> Option<ChangeEvent> {
        let first = self.state.first_command_for(key, Focus::Tab);
        let command = first.or_else(|| self.state.command_for(key, Focus::Tab))?;
        self.does(command)
    }

    fn runs(&mut self, command: OverviewCommand) -> Option<ChangeEvent> {
        self.does(ChangeCommand::InTheOverview(command))
    }

    fn does(&mut self, command: ChangeCommand) -> Option<ChangeEvent> {
        let mut events = self.state.handle(ChangeInput::Command(command));
        assert!(events.len() <= 1, "{events:?}");
        events.pop()
    }

    /// Where I am after `key`, by the name of a check or what somebody did.
    fn at(&self) -> String {
        let view = self.view();
        match view.place.as_ref().expect("I am somewhere") {
            Place::Stack => "stack".into(),
            Place::StackedChange { branch } => branch.clone(),
            Place::Check { name, .. } => name.clone(),
            Place::Passed => "passed".into(),
            Place::Description => "description".into(),
            Place::Entry(id) => {
                let said = &view.said.as_ref().expect("said").said;
                words::did(&said.entry(id).expect("an entry").what)
            }
        }
    }

    /// Goes to the last change of the stack: the checks are the next ones.
    fn goes_to_the_end_of_the_stack(&mut self) {
        assert_eq!(self.goes("s"), "stack");
        for branch in ["operations", "poll", "mount"] {
            assert_eq!(self.goes("down"), branch);
        }
    }

    fn goes(&mut self, key: &str) -> String {
        assert_eq!(self.press(key), None);
        self.at()
    }
}

fn page_of(event: ChangeEvent) -> Option<WebPage> {
    match event {
        ChangeEvent::PageOpened { page } => Some(page),
        _ => None,
    }
}

#[test]
fn what_failed_comes_first_and_the_counts_are_those_of_the_list() {
    let view = Stage::read().view();

    let shown = view.said.expect("the forge said it");
    let ChecksSaid::Known {
        counts,
        open,
        passed,
        left_out: 0,
    } = &shown.said.checks
    else {
        panic!("the forge said the checks");
    };
    let names = |lines: &[_]| -> Vec<String> {
        let names = lines
            .iter()
            .map(|it: &komrade_hq_change::overview::CheckLine| it.name.clone());
        names.collect()
    };
    assert_eq!(names(open), ["test", "lint"]);
    assert_eq!(names(passed), ["docs", "fmt"]);
    let of_the_list = Checks {
        passed: 2,
        failed: 1,
        running: 1,
    };
    assert_eq!(*counts, of_the_list);
    assert_eq!(shown.passed, Passed::Counted);
    assert_eq!(view.notice, None);
}

#[test]
fn what_happened_has_the_newest_first_and_commits_that_follow_each_other_are_one() {
    let mut content = said();
    let entries = &mut content.timeline.entries;
    entries.push(entry("lin", Happened::Unknown));
    entries.push(entry(
        "jonas",
        Happened::Review {
            verdict: ForgeVerdict::RequestedChanges,
            text: text(""),
            comments: 3,
            url: format!("{PAGE}#review-1"),
        },
    ));
    let content = PullRequestContent {
        state: ContentState::Read,
        last: Some(content),
    };

    let view = Stage::new(summary(HEAD), content).view();

    let entries = &view.said.as_ref().expect("said").said.entries;
    let did: Vec<_> = entries
        .iter()
        .map(|it| format!("{} {}", words::who(it, None), words::did(&it.what)))
        .collect();
    assert_eq!(
        did,
        [
            "jonas asked for changes, with 3 comments on lines",
            "mira added 1 commit ccccccc",
            "lin commented",
            "mira added 2 commits bbbbbbb",
        ]
    );
}

#[test]
fn checks_of_another_commit_say_so_until_the_forge_says_those_of_the_head() {
    let mut stage = Stage::read();
    let checks_are = |stage: &Stage| stage.view().said.expect("said").checks_are;
    assert_eq!(checks_are(&stage), ChecksAre::OfTheHead);

    stage.says(ContentChange::PullRequestChanged(Box::new(summary(
        NEXT_HEAD,
    ))));
    let another = ChecksAre::OfAnother {
        commit: "1111111".into(),
    };
    assert_eq!(checks_are(&stage), another);

    let next = ReadContent {
        head_commit: NEXT_HEAD.into(),
        ..said()
    };
    stage.now(ContentState::Read, LastSaid::Another(next));
    assert_eq!(checks_are(&stage), ChecksAre::OfTheHead);
}

#[test]
fn what_the_forge_said_stays_with_its_age_while_it_does_not_answer() {
    let mut stage = Stage::read();
    let why = WhyNotRead::NotAnswered(ForgeError::Unreachable {
        reason: "timed out".into(),
    });
    let before = stage.view().said.expect("said").said;

    stage.now(
        ContentState::NotRead { why: why.clone() },
        LastSaid::Same { at: nine() },
    );

    let view = stage.view();
    assert_eq!(view.notice, Some(Notice::NotRead(why)));
    let shown = view.said.expect("it stays");
    assert_eq!((shown.at, shown.age), (nine(), Age::Old));
    assert_eq!(shown.said, before);
}

#[test]
fn what_i_look_at_stays_while_a_daemon_that_just_started_reads_what_it_knew() {
    let mut stage = Stage::read();
    stage.goes_to_the_end_of_the_stack();
    let place = stage.goes("down");
    let before = stage.view().said.expect("said").said;

    stage.hear(just_started(summary(HEAD)));

    assert_eq!(stage.view().said.expect("it stays").said, before);
    assert_eq!(stage.at(), place);
}

#[test]
fn the_forge_is_not_said_to_be_asked_again_while_no_daemon_is_there_to_ask_it() {
    let mut stage = Stage::read();
    stage.now(ContentState::Reading, LastSaid::Same { at: nine() });
    assert_eq!(stage.view().notice, Some(Notice::Reading));
    let before = stage.view().said;

    let change = change();
    stage.state.handle(ChangeInput::StreamEnded { change });

    assert_eq!(stage.view().notice, None);
    assert_eq!(stage.view().said, before);
}

#[test]
fn what_was_said_of_a_pull_request_does_not_stand_under_the_next_one_of_its_branch() {
    let mut stage = Stage::read();
    let mut next = summary(HEAD);
    let pull_request = next.pull_request.as_mut().expect("it has one");
    pull_request.number += 1;

    stage.hear(just_started(next));

    let view = stage.view();
    assert_eq!(view.said, None);
    assert_eq!(view.notice, Some(Notice::Reading));
}

/// The first message of a daemon that did not read yet what the forge said before.
fn just_started(summary: ChangeSummary) -> ChangeMessage {
    StreamMessage::Snapshot(Snapshot {
        run: RunId::from_random_bits(2),
        revision: Revision::INITIAL,
        state: ChangeContent {
            summary,
            content: PullRequestContent {
                state: ContentState::Reading,
                last: None,
            },
            ..ChangeContent::default()
        },
    })
}

#[test]
fn a_change_says_why_there_is_nothing_to_show() {
    let nothing = |summary, state| {
        let view = Stage::new(summary, PullRequestContent { state, last: None }).view();
        assert_eq!(view.said, None);
        view.notice
    };
    let branch = ChangeSummary::default;
    assert_eq!(Stage::silent().view().notice, Some(Notice::NotSaid));
    assert_eq!(
        nothing(branch(), ContentState::NoPullRequest),
        Some(Notice::NoPullRequest)
    );
    assert_eq!(
        nothing(summary(HEAD), ContentState::NoPullRequest),
        Some(Notice::NotTold),
        "an older daemon never says that there is none"
    );
    assert_eq!(
        nothing(summary(HEAD), ContentState::Reading),
        Some(Notice::Reading)
    );
    assert!(ChangeState::new().overview().is_none(), "I am at no change");
}

#[test]
fn the_arrows_go_through_it_and_stop_at_its_ends() {
    let mut stage = Stage::read();
    assert_eq!(stage.view().place, None);

    let down: Vec<_> = (0..12).map(|_| stage.goes("down")).collect();
    assert_eq!(
        down,
        [
            "stack",
            "operations",
            "poll",
            "mount",
            "test",
            "lint",
            "passed",
            "description",
            "added 1 commit ccccccc",
            "commented",
            "added 2 commits bbbbbbb",
            "opened it",
        ]
    );
    assert_eq!(stage.goes("down"), "opened it");
    assert_eq!(stage.goes("up"), "added 2 commits bbbbbbb");
    assert_eq!(stage.goes("s"), "stack");
    assert_eq!(stage.goes("up"), "stack");
}

#[test]
fn the_arrows_get_past_checks_that_cannot_be_told_apart() {
    let failed = |name| check(name, CheckState::Failed);
    let checks = vec![
        failed("test"),
        failed("lint"),
        failed("test"),
        failed("fmt"),
    ];
    let content = PullRequestContent {
        state: ContentState::Read,
        last: Some(ReadContent {
            checks: HeadChecks::Known {
                checks,
                left_out: 0,
            },
            ..said()
        }),
    };
    let mut stage = Stage::new(summary(HEAD), content);

    stage.goes_to_the_end_of_the_stack();
    let way: Vec<String> = (0..4).map(|_| stage.goes("down")).collect();

    assert_eq!(way, ["test", "lint", "fmt", "description"]);
}

#[test]
fn enter_opens_the_page_of_where_i_am_and_lists_the_checks_that_passed() {
    let mut stage = Stage::read();
    assert_eq!(stage.press("enter"), None);
    stage.goes("s");
    assert_eq!(stage.view().command_for("enter", Focus::Tab), None);

    stage.goes_to_the_end_of_the_stack();
    stage.goes("down");
    let Some(ChangeEvent::PageOpened { page }) = stage.press("enter") else {
        panic!("a check has a page");
    };
    assert_eq!(page.as_str(), "https://example.com/checks/test");

    stage.goes("down");
    assert_eq!(stage.goes("down"), "passed");
    assert_eq!(stage.goes("enter"), "passed");
    assert_eq!(stage.view().said.expect("said").passed, Passed::Listed);
    assert_eq!(stage.goes("down"), "docs");

    let toggle = OverviewCommand::TogglePassed;
    assert_eq!(stage.runs(toggle), None);
    assert_eq!(stage.at(), "passed", "what I was at is not listed any more");
}

#[test]
fn i_stay_where_i_am_when_the_forge_says_more_and_next_to_it_when_that_is_gone() {
    let mut stage = Stage::read();
    (0..10).for_each(|_| drop(stage.press("down")));
    assert_eq!(stage.at(), "commented");

    let mut more = said();
    more.timeline.entries.push(entry("lin", comment(2)));
    stage.now(ContentState::Read, LastSaid::Another(more));
    let place = stage.view().place;
    assert_eq!(stage.goes("up"), "added 1 commit ccccccc");
    assert_eq!(stage.goes("down"), "commented");
    assert_eq!(stage.view().place, place);

    (0..6).for_each(|_| drop(stage.press("up")));
    assert_eq!(stage.at(), "test");
    let mut mended = said();
    mended.checks = HeadChecks::Known {
        checks: vec![check("lint", CheckState::Running)],
        left_out: 0,
    };
    stage.now(ContentState::Read, LastSaid::Another(mended));
    assert_eq!(stage.at(), "lint");
}

#[test]
fn its_stack_says_every_change_of_it_and_where_i_am() {
    let mut stage = Stage::silent();
    let mut summary = summary(HEAD);
    summary.stack_changes[1].branch = change().branch;
    stage.hear(fixtures::about(
        fixtures::without_base(),
        summary,
        HeadsNow::default(),
    ));

    let stack = stage.view().stack.expect("it is in one");

    assert_eq!(words::stack(&stack.place), "2 of 4");
    let is = |it: &StackLine| words::in_stack(it.is, OverviewLayout::OverTheCode);
    let marked: Vec<_> = stack.changes.iter().map(is).collect();
    assert_eq!(marked, [None, Some("you are here"), None, None]);
    let known = |it: &StackLine| it.change.pull_request.is_some();
    let known: Vec<_> = stack.changes.iter().map(known).collect();
    assert_eq!(known, [true, true, true, false]);
}

#[test]
fn who_opened_it_and_when_is_in_the_head_and_under_all_that_happened() {
    let mut stage = Stage::read();
    let view = stage.view();
    let line = view.pull_request.as_ref().expect("a pull request");
    let opened = &view.said.as_ref().expect("said").said.opened;
    assert_eq!(
        words::by_whom(line, Some(opened), nine()),
        "mira opened it 3 days ago, into operations"
    );
    assert_eq!(
        words::by_whom(line, None, nine()),
        "by mira, into operations"
    );

    (0..20).for_each(|_| drop(stage.press("down")));
    assert_eq!(stage.at(), "opened it");
    let page = stage.press("enter").and_then(page_of);
    assert_eq!(page.expect("a page").as_str(), PAGE);
}

#[test]
fn after_a_push_i_stay_at_the_check_of_the_same_name_and_with_it_when_it_passed() {
    let mut stage = Stage::read();
    stage.goes_to_the_end_of_the_stack();
    assert_eq!(
        (stage.goes("down"), stage.goes("down")),
        ("test".into(), "lint".into())
    );
    // The checks of the next head have pages of their own.
    let next = |lint| {
        let run = |name: &str, state| Check {
            url: Some(format!("https://example.com/checks/next/{name}")),
            ..check(name, state)
        };
        LastSaid::Another(ReadContent {
            checks: HeadChecks::Known {
                checks: vec![
                    run("docs", CheckState::Failed),
                    run("test", CheckState::Running),
                    run("lint", lint),
                ],
                left_out: 0,
            },
            ..said()
        })
    };

    stage.now(ContentState::Read, next(CheckState::Running));
    assert_eq!(stage.at(), "lint");
    let page = stage.press("enter").and_then(page_of);
    assert!(page.is_some_and(|it| it.as_str().ends_with("next/lint")));

    stage.now(ContentState::Read, next(CheckState::Passed));
    assert_eq!(stage.at(), "passed");
}

#[test]
fn a_place_is_remembered_for_each_change_until_it_leaves() {
    let mut stage = Stage::read();
    stage.goes_to_the_end_of_the_stack();
    stage.goes("down");
    let show = |subject| ChangeInput::Show {
        subject,
        by: SelectedBy::Me,
    };
    stage.state.handle(show(Subject::Nothing));
    assert_eq!(stage.state.overview(), None);
    let row = RowId::new("worktree:orders");
    stage.state.handle(show(Subject::one(row, change())));
    assert_eq!(stage.state.overview(), None, "a change opens on its files");
    stage.press("i");
    assert_eq!(stage.at(), "test");

    stage.says(ContentChange::Left);
    let view = stage.view();
    assert_eq!((view.place, view.said), (None, None));
}

#[test]
fn one_key_opens_it_and_goes_back_to_the_code_which_is_as_it_was() {
    let mut stage = Stage::read();
    assert_eq!(stage.press("escape"), None);
    let code = stage.state.view().clone();
    assert!(stage.state.code_is_in_front());

    assert_eq!(stage.press("i"), Some(ChangeEvent::OverviewOpened));
    assert!(!stage.state.code_is_in_front() && stage.state.is_in_front());
    for key in ["w", "x", "r", "v", "alt-a", "shift-t", "cmd-a", "cmd-c"] {
        let state = &stage.state;
        let first = state.first_command_for(key, Focus::Tab);
        let command = first.or_else(|| state.command_for(key, Focus::Tab));
        assert_eq!(command, None, "{key} is about code that I do not see");
    }
    assert_eq!(stage.press("i"), None);
    assert_eq!((stage.state.overview(), stage.state.view()), (None, &code));
}

#[test]
fn another_row_opens_on_its_files_and_the_same_one_leaves_the_overview_open() {
    let mut stage = Stage::read();
    let show = |row, by| ChangeInput::Show {
        subject: Subject::one(RowId::new(row), change()),
        by,
    };
    stage
        .state
        .handle(show("worktree:orders", SelectedBy::Itself));
    assert!(stage.state.overview().is_some());
    stage
        .state
        .handle(show("worktree:poll", SelectedBy::Itself));
    assert_eq!(stage.state.overview(), None);
}

#[test]
fn a_file_that_i_choose_comes_in_the_place_of_the_overview() {
    let mut stage = Stage::read();
    let path = FilePath::new("Cargo.toml");
    stage
        .state
        .handle(ChangeInput::Command(ChangeCommand::SelectFile { path }));
    assert_eq!(stage.state.overview(), None);
}

#[test]
fn the_key_of_the_stack_opens_the_overview_there_and_does_nothing_without_one() {
    let mut stage = Stage::read();
    stage.press("i");
    assert_eq!(stage.press("s"), Some(ChangeEvent::OverviewOpened));
    assert_eq!(stage.at(), "stack");

    let alone = ChangeSummary {
        stack: None,
        ..summary(HEAD)
    };
    stage.press("i");
    stage.says(ContentChange::PullRequestChanged(Box::new(alone)));
    assert_eq!(stage.press("s"), None);
    assert_eq!(stage.does(ChangeCommand::GoToTheStack), None);
    assert_eq!(stage.state.overview(), None);
}

#[test]
fn it_is_kept_where_the_overview_opens() {
    let mut stage = Stage::read();
    let layout = OverviewLayout::InPlaceOfTheCode;
    let command = ChangeCommand::LayOutTheOverview { layout };
    let options = ChangeOptions {
        overview: layout,
        ..ChangeOptions::default()
    };
    let changed = Some(ChangeEvent::OptionsChanged(options));
    assert_eq!(stage.does(command.clone()), changed);
    assert_eq!(stage.does(command), None);
}

#[test]
fn the_forge_is_asked_again_also_before_anything_is_said() {
    let asked = Some(ChangeEvent::ForgeAsked);
    assert_eq!(Stage::read().runs(OverviewCommand::AskAgain), asked);
    assert_eq!(Stage::silent().runs(OverviewCommand::AskAgain), asked);
}

#[test]
fn every_place_has_one_row_and_a_part_with_nothing_to_say_has_none() {
    let mut stage = Stage::read();
    stage.runs(OverviewCommand::TogglePassed);
    let view = stage.view();
    let all = [Part::Stack, Part::Checks, Part::Description, Part::Timeline];
    let rows = view.rows(&all);
    let places: Vec<_> = rows.iter().filter_map(|it| view.place_of(*it)).collect();
    assert_eq!(places, view.places());
    let beside = view.rows(&[Part::Checks, Part::Stack]);
    assert_eq!(beside.first(), Some(&Row::ChecksHead));
    assert_eq!(beside.last(), Some(&Row::StackChange(3)));

    let silent = Stage::new(ChangeSummary::default(), PullRequestContent::default());
    assert_eq!(silent.view().rows(&all), [Row::WhyNothing]);
}

#[test]
fn an_entry_shows_the_beginning_of_a_text_that_never_ends() {
    let mut long = said();
    long.timeline.entries = vec![entry(
        "lin",
        Happened::Comment {
            text: text(&"- a\n".repeat(16_000)),
            url: format!("{PAGE}#comment-1"),
        },
    )];
    let content = PullRequestContent {
        state: ContentState::Read,
        last: Some(long),
    };
    let view = Stage::new(summary(HEAD), content).view();
    let text = &view.said.as_ref().expect("said").said.entries[0].text;
    let (blocks, shown) = text.beginning();
    assert_eq!((blocks.len(), shown), (60, Shown::Cut));
    let short = Stage::read().view().said.expect("said");
    let (blocks, shown) = short.said.entries[1].text.beginning();
    assert_eq!((blocks.len(), shown), (1, Shown::Whole));
}

#[test]
fn commits_that_come_to_others_are_the_entry_that_i_am_at() {
    let mut stage = Stage::read();
    (0..9).for_each(|_| drop(stage.press("down")));
    assert_eq!(stage.at(), "added 1 commit ccccccc");
    let mut more = said();
    more.timeline.entries.push(entry("mira", commit("d")));
    stage.now(ContentState::Read, LastSaid::Another(more));
    assert_eq!(stage.at(), "added 2 commits ddddddd");
    assert!(matches!(
        &stage.view().said.expect("said").said.entries[0].what,
        Did::Commits { count: 2, .. }
    ));
}

#[test]
fn the_made_up_changes_have_an_overview_in_each_of_its_ways() {
    let of = |number| {
        let mut summary = summary(HEAD);
        summary.pull_request.as_mut().expect("one").number = number;
        let message = fixtures::about(fixtures::without_base(), summary, HeadsNow::default());
        let mut stage = Stage::silent();
        stage.hear(message);
        stage.view()
    };
    let of_the_row = summary(HEAD).pull_request.expect("one").checks;
    let shown = of(105);
    assert_eq!(shown.notice, None);
    let said = shown.said.expect("the forge said it").said;
    assert!(!said.description.blocks().is_empty() && !said.entries.is_empty());
    assert!(
        matches!(&said.checks, ChecksSaid::Known { counts, .. } if Some(*counts) == of_the_row)
    );
    let old = of(fixtures::NOT_ANSWERED);
    assert!(matches!(old.notice, Some(Notice::NotRead(_))) && old.said.is_some());
    assert_eq!(of(fixtures::ON_ITS_WAY).notice, Some(Notice::Reading));
    let branch = fixtures::about(
        fixtures::without_base(),
        ChangeSummary::default(),
        HeadsNow::default(),
    );
    let mut stage = Stage::silent();
    stage.hear(branch);
    assert_eq!(stage.view().notice, Some(Notice::NoPullRequest));
}

fn another(branch: &str) -> ChangeRef {
    ChangeRef {
        branch: branch.into(),
        ..change()
    }
}

fn shows(stage: &mut Stage, change: ChangeRef) -> Vec<ChangeEvent> {
    stage.state.handle(ChangeInput::Show {
        subject: Subject::one(RowId::new(format!("row:{}", change.branch)), change),
        by: SelectedBy::Me,
    })
}

#[test]
fn enter_on_a_change_of_the_stack_goes_to_its_overview_and_escape_goes_back_to_this_one() {
    let mut stage = Stage::read();
    stage.goes_to_the_end_of_the_stack();
    let goes_to = |branch| {
        let change = another(branch);
        Some(ChangeEvent::GoesToChange { change })
    };

    assert_eq!(stage.press("enter"), goes_to("mount"));
    shows(&mut stage, another("mount"));
    assert!(stage.state.overview().is_some(), "it stays open");

    let back = stage.press("escape");
    assert_eq!(back, Some(ChangeEvent::GoesToChange { change: change() }));
    shows(&mut stage, change());
    assert_eq!(stage.at(), "mount", "where I was");
    assert_eq!(stage.press("escape"), None);
    assert!(stage.state.overview().is_none(), "then to the code");
}

#[test]
fn the_overview_closes_when_another_row_comes_than_the_one_of_the_stack_that_i_went_to() {
    let mut stage = Stage::read();
    stage.goes_to_the_end_of_the_stack();
    stage.press("enter");
    shows(&mut stage, another("elsewhere"));
    assert!(stage.state.overview().is_none());

    shows(&mut stage, another("mount"));
    assert!(stage.state.overview().is_none(), "I am not on my way there");
}

#[test]
fn a_change_of_the_stack_that_is_not_listed_opens_as_any_other_when_i_choose_it_later() {
    let mut stage = Stage::read();
    stage.goes_to_the_end_of_the_stack();
    stage.press("enter");
    let not_listed = ChangeInput::NotListed(another("mount"));
    stage.state.handle(not_listed);
    assert!(stage.state.overview().is_some(), "I am where I was");

    shows(&mut stage, another("mount"));
    assert!(stage.state.overview().is_none(), "changes open on the code");
}

#[test]
fn the_key_that_opens_it_closes_it_at_once_and_then_there_is_no_way_back() {
    let mut stage = Stage::read();
    stage.goes_to_the_end_of_the_stack();
    stage.press("enter");
    shows(&mut stage, another("mount"));
    assert_eq!(stage.press("i"), None);
    assert!(stage.state.overview().is_none());

    assert_eq!(stage.press("i"), Some(ChangeEvent::OverviewOpened));
    assert_eq!(stage.press("escape"), None);
    assert!(stage.state.overview().is_none());
}

#[test]
fn i_am_at_the_head_of_the_stack_when_the_change_i_was_at_leaves_it() {
    let mut stage = Stage::read();
    stage.goes_to_the_end_of_the_stack();
    let mut smaller = summary(HEAD);
    smaller.stack_changes.pop();
    stage.says(ContentChange::PullRequestChanged(Box::new(smaller)));
    assert_eq!(stage.at(), "stack");
    assert_eq!(stage.goes("down"), "operations");
}

#[test]
fn only_what_i_do_says_that_i_went_somewhere() {
    let mut stage = Stage::read();
    stage.goes_to_the_end_of_the_stack();
    assert_eq!(stage.goes("down"), "test");
    let went = stage.view().went;
    let mut passed = said();
    passed.checks = HeadChecks::Known {
        checks: vec![check("test", CheckState::Passed)],
        left_out: 0,
    };
    stage.now(ContentState::Read, LastSaid::Another(passed));
    assert_eq!((stage.at().as_str(), stage.view().went), ("passed", went));

    stage.goes("s");
    let went = stage.view().went;
    stage.goes("s");
    assert!(
        stage.view().went > went,
        "it scrolls back when I press it again"
    );
}

#[test]
fn what_i_click_is_in_sight_already_and_nothing_is_scrolled_to_its_beginning() {
    let mut stage = Stage::read();
    let went = stage.view().went;
    let place = Place::Description;
    stage.runs(OverviewCommand::GoTo { place });
    assert_eq!(
        (stage.at().as_str(), stage.view().went),
        ("description", went)
    );
}

#[test]
fn what_i_did_is_said_as_mine_where_the_pull_request_says_who_i_am() {
    let who = |concern| {
        let mut mine = summary(HEAD);
        let pull_request = mine.pull_request.as_mut().expect("it has one");
        pull_request.concern = Some(concern);
        let content = PullRequestContent {
            state: ContentState::Read,
            last: Some(said()),
        };
        let view = Stage::new(mine, content).view();
        let said = &view.said.as_ref().expect("said").said;
        let entries = said.entries.iter().chain([&said.opened]);
        let names = entries.map(|it| words::who(it, view.me()).to_owned());
        names.collect::<Vec<_>>()
    };
    assert_eq!(who(Concern::OpenedByMe), ["you", "lin", "you", "you"]);
    assert_eq!(who(Concern::AsksMyReview), ["mira", "lin", "mira", "mira"]);
}
