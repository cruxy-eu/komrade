//! The dialog as the window drives it: what I do, what it asks of the daemon, and what comes back.

use komrade_hq_start::fixtures::{self, Creating};
use komrade_hq_start::{
    BaseView, ButtonView, Field, FirstSession, FormView, MenuOf, NoAnswer, Outcome, Places,
    ProjectPlace, Question, SessionRuns, StartCommand, StartEvent, StartInput, StartState,
    StartView, Symbol, repeats,
};
use komrade_kernel::{BranchName, FolderName, ProjectName, SessionId, WorkspaceAddress};
use komrade_sessions_api::CommandLine;
use komrade_workspaces_api::{AskForge, Proposal, ProposeWorkspace, StartOn, StartWorkspace};

fn project(name: &str) -> ProjectName {
    name.parse().unwrap()
}

fn folder(name: &str) -> FolderName {
    name.parse().unwrap()
}

fn branch(name: &str) -> BranchName {
    BranchName::new(name).unwrap()
}

fn address(workspace: &str) -> WorkspaceAddress {
    workspace.parse().unwrap()
}

/// The dialog with a daemon that knows what the fixtures hold.
#[derive(Default)]
struct Window {
    start: StartState,
    /// What it asked for that no answer came to: making something.
    said: Vec<StartEvent>,
}

impl Window {
    /// A window whose dialog is open, in the folder `0.19` of the project `platform`.
    fn in_0_19() -> Self {
        let mut window = Self::default();
        window.open(Some("platform"), &["0.19"]);
        window
    }

    fn open(&mut self, at: Option<&str>, folders: &[&str]) {
        self.take(StartInput::Open {
            project: at.map(project),
            folders: folders.iter().map(|it| folder(it)).collect(),
        });
    }

    /// Hands the dialog `input`, and answers what it asks until it asks for nothing that only reads.
    fn take(&mut self, input: StartInput) {
        let mut inputs = vec![input];
        while let Some(input) = inputs.pop() {
            for event in self.start.handle(input) {
                match event {
                    StartEvent::PlacesAsked { question, .. } => inputs.push(StartInput::Places {
                        question,
                        answer: Ok(fixtures::places()),
                    }),
                    StartEvent::BranchesAsked { question, list, .. } => {
                        inputs.push(StartInput::Branches {
                            question,
                            answer: Ok(fixtures::branches(&list)),
                        });
                    }
                    StartEvent::ProposalsAsked {
                        question, propose, ..
                    } => {
                        inputs.push(StartInput::Proposals {
                            question,
                            answer: fixtures::proposals(&propose),
                        });
                    }
                    other => self.said.push(other),
                }
            }
        }
    }

    fn run(&mut self, command: StartCommand) {
        self.take(StartInput::Command(command));
    }

    fn press(&mut self, key: &str) {
        let command = self.start.command_for(key).expect("the key does something");
        self.run(command);
    }

    fn type_in(&mut self, field: Field, text: &str) {
        let text = text.to_owned();
        self.run(StartCommand::Type { field, text });
    }

    fn form(&self) -> &FormView {
        form(&self.start)
    }

    /// What it said since I last asked.
    fn said(&mut self) -> Vec<StartEvent> {
        std::mem::take(&mut self.said)
    }

    /// Presses the button, and returns what is to be made.
    fn create(&mut self) -> (Question, StartWorkspace, Option<SessionRuns>) {
        self.said();
        self.run(StartCommand::Create);
        let mut said = self.said();
        said.retain(|it| *it != StartEvent::PreferencesChanged);
        match said.as_slice() {
            [
                StartEvent::WorkspaceAsked {
                    question,
                    start,
                    session,
                },
            ] => (*question, start.as_ref().clone(), session.clone()),
            other => panic!("one workspace is asked for, and not {other:?}"),
        }
    }

    fn end(&mut self, question: Question, outcome: Outcome) {
        self.take(StartInput::Ended { question, outcome });
    }

    fn choose_session(&mut self, label: &str) {
        self.run(StartCommand::ToggleMenu {
            of: MenuOf::Session,
        });
        let at = self.lines().iter().position(|it| *it == label);
        let at = at.expect("it is offered");
        self.run(StartCommand::ChooseLine { at });
    }

    /// Opens the list of the projects, with `query` in its search.
    fn look_for(&mut self, query: &str) {
        self.run(StartCommand::ToggleMenu {
            of: MenuOf::Project,
        });
        let query = query.to_owned();
        self.run(StartCommand::Search { query });
    }

    /// Chooses the project, or the folder of one, whose path is `path`.
    fn choose(&mut self, path: &str) {
        self.look_for("");
        let at = self.lines().iter().position(|it| *it == path);
        let at = at.expect("it is listed");
        self.run(StartCommand::ChooseLine { at });
    }

    /// The labels of the lines of the open list.
    fn lines(&self) -> Vec<&str> {
        let menu = self.form().menu.as_ref().expect("a list is open");
        menu.lines.iter().map(|it| it.label.as_str()).collect()
    }
}

fn form(start: &StartState) -> &FormView {
    match start.view() {
        Some(StartView::Form(form)) => form,
        other => panic!("the dialog can be filled in, and is not {other:?}"),
    }
}

/// The dialog in the folder `0.19` of `platform` with `text` typed, and with the workspace being made.
fn making(text: &str) -> (Window, Question) {
    let mut window = Window::in_0_19();
    window.type_in(Field::StartFrom, text);
    let (question, ..) = window.create();
    (window, question)
}

#[test]
fn it_opens_at_my_place_and_says_what_it_will_make_before_i_create() {
    let mut window = Window::in_0_19();
    assert_eq!(window.said(), [StartEvent::Opened]);
    let form = window.form();
    assert_eq!(form.project, "platform/0.19");
    assert_eq!(form.base, BaseView::Chosen("release/0.19".to_owned()));
    assert_eq!(form.field, Field::StartFrom);
    assert_eq!(form.makes, None);
    let hint =
        "A name, a number like #1234, a branch,\nor a GitHub link to a pull request or an issue";
    assert_eq!(form.results.hint, Some(hint));
    assert_eq!(form.takes, "Name, #1234, branch or link");
    assert_eq!(form.button, ButtonView::Off("Create"));

    window.type_in(Field::StartFrom, "Partition metrics");
    assert_eq!(window.form().results.hint, None);
    let makes = window.form().makes.as_ref().expect("a workspace to make");
    assert_eq!(makes.workspace, "platform/0.19/partition-metrics");
    assert_eq!(makes.branch, "partition-metrics");
    assert_eq!(makes.in_repositories, "new in gizmos and widgets");
    assert_eq!(window.form().button, ButtonView::On("Create"));
}

#[test]
fn it_sends_the_name_and_the_branch_that_i_saw_and_sends_them_once() {
    let mut window = Window::in_0_19();
    window.type_in(Field::StartFrom, "Partition metrics");
    let (_, start, session) = window.create();
    assert_eq!(start.project, project("platform"));
    assert_eq!(start.folders, [folder("0.19")]);
    assert_eq!(start.prompt, "Partition metrics");
    assert_eq!(start.name, Some("partition-metrics".parse().unwrap()));
    assert_eq!(
        start.branch,
        Some(StartOn::New(branch("partition-metrics")))
    );
    assert_eq!(start.base, Some(branch("release/0.19")));
    assert_eq!(session, Some(SessionRuns::Shell));
    assert_eq!(window.form().button, ButtonView::Running("Creating…"));

    window.press("cmd-enter");
    window.type_in(Field::StartFrom, "another one");
    assert_eq!(window.said(), [], "one is being made");
    assert_eq!(window.form().input, "Partition metrics");
}

#[test]
fn a_branch_that_is_there_is_checked_out_as_it_is() {
    let mut window = Window::in_0_19();
    window.type_in(Field::StartFrom, "feat/live-tail");
    assert_eq!(window.form().base, BaseView::AsItIs);
    window.run(StartCommand::ToggleMenu { of: MenuOf::Base });
    assert_eq!(window.form().menu, None, "it starts from no other branch");

    let (_, start, _) = window.create();
    assert_eq!(
        start.branch,
        Some(StartOn::Existing(branch("feat/live-tail")))
    );
    assert_eq!(start.base, None);
    assert_eq!(start.repositories.len(), 1, "only where the branch is");
}

#[test]
fn a_workspace_that_is_there_is_opened_and_another_name_is_one_line_below() {
    let mut window = Window::in_0_19();
    window.type_in(Field::StartFrom, "scratch");
    assert_eq!(window.form().button, ButtonView::On("Open workspace"));
    assert_eq!(window.form().makes, None);
    window.press("down");
    let makes = window.form().makes.as_ref().expect("a workspace to make");
    assert_eq!(makes.workspace, "platform/0.19/scratch-2");
    window.press("up");

    window.said();
    window.press("cmd-enter");
    assert_eq!(
        window.said(),
        [
            StartEvent::Closed,
            StartEvent::WorkspaceChosen {
                workspace: address("platform/0.19/scratch"),
                session: None,
            }
        ]
    );
    assert_eq!(window.start.view(), None);
}

/// The titles of the lines that my words were read as, `>` before the one that I am at.
fn titles(form: &FormView) -> Vec<String> {
    let lines = form.results.lines.iter();
    lines
        .map(|it| match it.is_chosen {
            true => format!("> {}", it.title),
            false => it.title.clone(),
        })
        .collect()
}

#[test]
fn a_pull_request_is_shown_with_its_state_and_its_branch_goes_into_its_base() {
    let mut window = Window::in_0_19();
    window.type_in(Field::StartFrom, "#34");

    let form = window.form();
    assert_eq!(titles(form), ["> fix(client): retry after a timeout"]);
    let line = &form.results.lines[0];
    assert_eq!(line.symbol, Symbol::PullRequest);
    assert_eq!(line.under, "Pull request widgets#34, draft, by mira");
    assert!(line.as_of.is_some(), "its forge said so before");
    assert_eq!(form.base, BaseView::GoesInto("main".to_owned()));
    let makes = form.makes.as_ref().expect("a workspace to make");
    assert_eq!(makes.workspace, "platform/0.19/retry-after-a-timeout");
    assert_eq!(makes.branch, "fix/retry-timeout");
    assert_eq!(makes.in_repositories, "checked out in widgets");
    let behind = "your fix/retry-timeout, 3 commits behind origin";
    assert_eq!(makes.from.as_deref(), Some(behind));

    let (_, start, _) = window.create();
    let on_it = StartOn::Existing(branch("fix/retry-timeout"));
    assert_eq!(start.branch, Some(on_it));
    assert_eq!(start.prompt, "fix(client): retry after a timeout");
    assert_eq!(start.base, None);
}

#[test]
fn an_issue_gets_its_branch_in_its_own_repository_alone() {
    let mut window = Window::in_0_19();
    window.type_in(Field::StartFrom, "gizmos#12");

    let line = &window.form().results.lines[0];
    assert_eq!(line.symbol, Symbol::Issue);
    assert_eq!(line.under, "Issue gizmos#12, open, by mira");
    assert_eq!(line.as_of, None);
    let makes = window.form().makes.as_ref().expect("a workspace to make");
    assert_eq!(makes.branch, "12-live-tail-stops-after-a-while");
    assert_eq!(makes.in_repositories, "new in gizmos");

    let (_, start, _) = window.create();
    let repositories: Vec<&str> = start.repositories.iter().map(|it| it.name()).collect();
    assert_eq!(repositories, ["gizmos"]);
    assert_eq!(start.prompt, "Live tail stops after a while");
}

#[test]
fn nothing_is_created_of_two_with_one_number_until_i_choose() {
    let mut window = Window::in_0_19();
    window.type_in(Field::StartFrom, "#88");
    assert_eq!(
        titles(window.form()),
        [
            "Gizmos wobble at full speed",
            "feat: spin widgets in batches"
        ]
    );
    let which_one = Some("Two repositories have #88. Which one?");
    assert_eq!(window.form().results.which_one.as_deref(), which_one);
    assert_eq!(window.form().button, ButtonView::Off("Create"));
    window.said();
    window.press("cmd-enter");
    assert_eq!(window.said(), []);

    window.press("down");
    let makes = window.form().makes.as_ref().expect("a workspace to make");
    assert_eq!(makes.branch, "88-gizmos-wobble-at-full-speed");
    window.press("down");
    assert_eq!(window.form().results.which_one.as_deref(), which_one);
    let makes = window.form().makes.as_ref().expect("a workspace to make");
    assert_eq!(makes.branch, "feat/batch-spin");
    assert_eq!(makes.first.as_deref(), Some("The branch is fetched first."));

    window.press("up");
    window.type_in(Field::Name, "wobble");
    let makes = window.form().makes.as_ref().expect("still the one I chose");
    assert_eq!(makes.workspace, "platform/0.19/wobble");
    assert_eq!(makes.in_repositories, "new in gizmos");
}

#[test]
fn a_number_that_nothing_has_says_so_and_can_be_the_name() {
    let mut window = Window::in_0_19();
    window.type_in(Field::StartFrom, "#9999");

    let form = window.form();
    assert_eq!(
        titles(form),
        ["No #9999 in gizmos or widgets", "New workspace “9999”"]
    );
    let [none, name] = form.results.lines.as_slice() else {
        panic!("two lines: {form:?}");
    };
    assert_eq!(none.symbol, Symbol::Alert);
    assert_eq!(none.under, "No pull request and no issue has this number");
    assert_eq!(none.asks_once, None);
    assert_eq!((none.is_dull, name.is_dull), (true, false));
    assert_eq!(name.under, "Use the number as the name");
    assert_eq!(form.button, ButtonView::Off("Create"), "I choose it first");
    window.run(StartCommand::ChooseProposal { at: 0 });
    assert_eq!(window.form().makes, None, "the first line only says it");

    window.press("down");
    let makes = window.form().makes.as_ref().expect("a workspace to make");
    assert_eq!(makes.workspace, "platform/0.19/9999");
    window.press("up");
    window.type_in(Field::Name, "wobble");
    let makes = window.form().makes.as_ref().expect("still the one I chose");
    assert_eq!(makes.workspace, "platform/0.19/wobble");
    let (_, start, _) = window.create();
    assert_eq!(start.name, Some("wobble".parse().unwrap()));

    let mut window = Window::in_0_19();
    window.type_in(Field::StartFrom, "#9999");
    window.press("down");
    window.type_in(Field::StartFrom, "#9998");
    assert_eq!(window.form().makes, None, "I chose the other number");
}

#[test]
fn what_no_workspace_starts_from_says_why() {
    let mut window = Window::in_0_19();
    window.type_in(Field::StartFrom, "https://example.com/acme/gears/pull/1");
    let [line] = window.form().results.lines.as_slice() else {
        panic!("one line: {:?}", window.form());
    };
    assert_eq!(line.title, "No project has acme/gears");
    assert_eq!(line.under, "Add the repository to a project first");
    assert!(line.is_dull);
    assert_eq!(window.form().button, ButtonView::Off("Create"));

    window.type_in(Field::StartFrom, "#56");
    assert_eq!(titles(window.form()), ["> docs: correct the examples"]);
    let note = window.form().results.note.as_deref().expect("why");
    assert!(note.contains("comes from a fork"), "{note}");
    assert_eq!(window.form().problem, None, "it is said once");
    window.said();
    window.press("cmd-enter");
    assert_eq!(window.said(), []);
}

#[test]
fn an_issue_that_has_a_workspace_opens_that() {
    let mut window = Window::in_0_19();
    window.type_in(Field::StartFrom, "#61");
    assert_eq!(window.form().button, ButtonView::On("Open workspace"));
    let line = &window.form().results.lines[0];
    assert_eq!(line.symbol, Symbol::Workspace);
    assert_eq!(
        line.under,
        "Issue gizmos#61 is already in platform/0.19/scratch"
    );
}

#[test]
fn a_link_of_another_project_brings_the_dialog_there() {
    let mut window = Window::default();
    window.open(Some("gadgets"), &[]);
    window.type_in(
        Field::StartFrom,
        "https://example.com/acme/gizmos/issues/12",
    );

    assert_eq!(window.form().project, "platform");
    let makes = window.form().makes.as_ref().expect("a workspace to make");
    assert_eq!(makes.workspace, "platform/live-tail-stops-after-a-while");
}

/// Opens the dialog with every answer but the proposals, and returns it.
fn without_proposals() -> StartState {
    let mut start = StartState::default();
    let mut inputs = vec![StartInput::Open {
        project: Some(project("platform")),
        folders: Vec::new(),
    }];
    while let Some(input) = inputs.pop() {
        for event in start.handle(input) {
            match event {
                StartEvent::PlacesAsked { question, .. } => inputs.push(StartInput::Places {
                    question,
                    answer: Ok(fixtures::places()),
                }),
                StartEvent::BranchesAsked { question, list, .. } => {
                    inputs.push(StartInput::Branches {
                        question,
                        answer: Ok(fixtures::branches(&list)),
                    })
                }
                _ => {}
            }
        }
    }
    start
}

fn typed(start: &mut StartState, text: &str) -> Vec<StartEvent> {
    start.handle(StartInput::Command(StartCommand::Type {
        field: Field::StartFrom,
        text: text.to_owned(),
    }))
}

/// Sets the name of the workspace myself.
fn named(start: &mut StartState, name: &str) -> Vec<StartEvent> {
    start.handle(StartInput::Command(StartCommand::Type {
        field: Field::Name,
        text: name.to_owned(),
    }))
}

fn asked(events: &[StartEvent]) -> (Question, ProposeWorkspace) {
    match events {
        [
            StartEvent::ProposalsAsked {
                question, propose, ..
            },
        ] => (*question, propose.clone()),
        other => panic!("one proposal is asked for, and not {other:?}"),
    }
}

#[test]
fn one_proposal_is_asked_at_a_time_and_an_old_one_can_not_be_created() {
    let mut start = without_proposals();
    let (first, propose) = asked(&typed(&mut start, "l"));
    assert_eq!(typed(&mut start, "lo"), []);
    assert_eq!(typed(&mut start, "login"), []);

    let answer = StartInput::Proposals {
        question: first,
        answer: fixtures::proposals(&propose),
    };
    let (second, propose) = asked(&start.handle(answer.clone()));
    assert_eq!(propose.input, "login", "what I typed between is not asked");
    assert_eq!(form(&start).results.lines, [], "it is about an older text");
    assert_eq!(form(&start).makes, None);
    assert_eq!(form(&start).button, ButtonView::Off("Create"));
    assert_eq!(start.handle(answer), [], "a late answer is left out");
    start.handle(StartInput::Proposals {
        question: second,
        answer: fixtures::proposals(&propose),
    });
    let makes = form(&start).makes.as_ref().expect("a workspace to make");
    assert_eq!(makes.workspace, "platform/login");

    let of_login = form(&start).results.clone();
    typed(&mut start, "logins");
    assert_eq!(form(&start).results, of_login, "nothing flickers");
    assert_eq!(form(&start).button, ButtonView::Off("Create"));
}

#[test]
fn a_number_is_asked_about_once_i_stop_typing_and_only_the_last_one_counts() {
    let mut start = without_proposals();
    let waits = |events: &[StartEvent]| match events {
        [StartEvent::ProposalsAsked { after, .. }] => !after.is_zero(),
        other => panic!("one proposal is asked for, and not {other:?}"),
    };
    let first = typed(&mut start, "#1");
    let second = typed(&mut start, "#12");
    assert!(waits(&first) && waits(&second));
    let note = form(&start).results.note.as_deref();
    assert_eq!(note, Some("Looking up #12…"));

    let (question, propose) = asked(&first);
    let answer = fixtures::proposals(&propose);
    assert_eq!(start.handle(StartInput::Proposals { question, answer }), []);
    let note = form(&start).results.note.as_deref();
    assert_eq!(note, Some("Looking up #12…"), "the first is not shown");

    let (question, propose) = asked(&second);
    let answer = fixtures::proposals(&propose);
    assert_eq!(start.handle(StartInput::Proposals { question, answer }), []);
    assert_eq!(titles(form(&start)), ["> Live tail stops after a while"]);
    assert!(!waits(&typed(&mut start, "login")), "a name needs no forge");
}

#[test]
fn a_forge_that_is_off_is_asked_once_when_i_say_so_and_never_because_i_type() {
    let mut start = without_proposals();
    let (question, propose) = asked(&typed(&mut start, "#77"));
    assert_eq!(propose.ask, AskForge::IfOn);
    let answer = fixtures::proposals(&propose);
    start.handle(StartInput::Proposals { question, answer });
    let line = &form(&start).results.lines[0];
    assert_eq!(line.title, "#77 is not known here");
    assert_eq!(line.under, "GitHub is switched off");
    assert_eq!(line.asks_once, Some("Ask once"));
    assert_eq!(form(&start).results.lines[1].title, "New workspace “77”");

    let command = start.command_for("enter").expect("it asks once");
    let (question, once) = asked(&start.handle(StartInput::Command(command)));
    assert_eq!((once.input.as_str(), once.ask), ("#77", AskForge::Once));
    let note = form(&start).results.note.as_deref();
    assert_eq!(note, Some("Looking up #77…"));
    let again = start.handle(StartInput::Command(StartCommand::AskOnce));
    assert_eq!(again, [], "it is asked already");
    let answer = fixtures::proposals(&once);
    assert_eq!(start.handle(StartInput::Proposals { question, answer }), []);
    assert_eq!(titles(form(&start)), ["> Labels fall off in the rain"]);
    assert_eq!(form(&start).button, ButtonView::On("Create"));

    let (_, propose) = asked(&named(&mut start, "rain"));
    assert_eq!(propose.ask, AskForge::IfOn);
    let (_, propose) = asked(&typed(&mut start, "#7"));
    assert_eq!(propose.ask, AskForge::IfOn);
}

#[test]
fn a_number_that_is_slow_does_not_hold_up_a_name_that_i_type_after_it() {
    let mut start = without_proposals();
    let (question, propose) = asked(&typed(&mut start, "#12"));
    let answer = fixtures::proposals(&propose);
    start.handle(StartInput::Proposals { question, answer });
    // This one is asked at once, and is not answered.
    asked(&named(&mut start, "tail"));

    let events = typed(&mut start, "login");
    let (question, propose) = asked(&events);
    assert!(
        matches!(events.as_slice(), [StartEvent::ProposalsAsked { after, .. }] if after.is_zero()),
        "a name is asked at once"
    );
    let answer = fixtures::proposals(&propose);
    start.handle(StartInput::Proposals { question, answer });
    assert_eq!(form(&start).button, ButtonView::On("Create"));
    assert!(!create(&mut start).is_empty());
}

fn create(start: &mut StartState) -> Vec<StartEvent> {
    start.handle(StartInput::Command(StartCommand::Create))
}

/// What is proposed for `text` when I pressed the button before it was, `then` did something, and it came.
fn created_early(text: &str, then: impl FnOnce(&mut StartState)) -> (StartState, Vec<StartEvent>) {
    let mut start = without_proposals();
    let (question, propose) = asked(&typed(&mut start, text));
    assert_eq!(create(&mut start), []);
    assert_eq!(form(&start).button, ButtonView::Off("Creating…"));
    then(&mut start);
    let answer = fixtures::proposals(&propose);
    let mut events = start.handle(StartInput::Proposals { question, answer });
    events.retain(|it| *it != StartEvent::PreferencesChanged);
    (start, events)
}

#[test]
fn a_create_before_the_proposal_is_done_when_that_is_what_i_typed() {
    let new = StartOn::New(branch("login"));
    let there = StartOn::Existing(branch("feat/live-tail"));
    for (text, on) in [("login", new), ("feat/live-tail", there)] {
        let (start, events) = created_early(text, |_| {});
        let [StartEvent::WorkspaceAsked { start: made, .. }] = events.as_slice() else {
            panic!("`{text}` is made: {events:?}");
        };
        assert_eq!(made.branch, Some(on));
        assert_eq!(form(&start).button, ButtonView::Running("Creating…"));
    }

    // One that is there already is only shown.
    let (mut start, events) = created_early("scratch", |_| {});
    assert_eq!(events, []);
    assert_eq!(form(&start).button, ButtonView::On("Open workspace"));
    assert_eq!(start.handle(StartInput::DaemonHeard), []);
}

#[test]
fn a_checkout_of_another_branch_than_i_typed_waits_for_me() {
    let mut start = without_proposals();
    let (question, mut propose) = asked(&typed(&mut start, "live-tail"));
    create(&mut start);
    propose.input = "feat/live-tail".to_owned();
    let answer = fixtures::proposals(&propose);
    let events = start.handle(StartInput::Proposals { question, answer });
    assert_eq!(events, []);
    assert_eq!(form(&start).button, ButtonView::On("Create"));
}

#[test]
fn a_create_before_the_proposal_is_forgotten_when_i_type_on_or_close() {
    let mut start = without_proposals();
    let (first, propose) = asked(&typed(&mut start, "login"));
    create(&mut start);
    typed(&mut start, "logins");
    assert_eq!(form(&start).button, ButtonView::Off("Create"));
    let answer = fixtures::proposals(&propose);
    let question = first;
    let (question, propose) = asked(&start.handle(StartInput::Proposals { question, answer }));
    let answer = fixtures::proposals(&propose);
    assert_eq!(start.handle(StartInput::Proposals { question, answer }), []);
    assert_eq!(form(&start).button, ButtonView::On("Create"));

    let mut start = without_proposals();
    let (question, propose) = asked(&typed(&mut start, "login"));
    create(&mut start);
    start.handle(StartInput::Command(StartCommand::Close));
    let answer = fixtures::proposals(&propose);
    assert_eq!(start.handle(StartInput::Proposals { question, answer }), []);
}

fn no_daemon() -> NoAnswer {
    let reason = "no daemon answers".to_owned();
    NoAnswer::NotNow { reason }
}

#[test]
fn a_failed_proposal_is_asked_again_once_the_daemon_is_heard_and_a_refusal_is_not() {
    let mut start = without_proposals();
    let (question, propose) = asked(&typed(&mut start, "login"));
    create(&mut start);
    let answer = Err(no_daemon());
    assert_eq!(start.handle(StartInput::Proposals { question, answer }), []);
    let note = form(&start).results.note.as_deref();
    assert_eq!(note, Some("No daemon answers."));
    assert_eq!(form(&start).button, ButtonView::Off("Create"));

    let (question, again) = asked(&start.handle(StartInput::DaemonHeard));
    assert_eq!(again, propose);
    assert_eq!(
        start.handle(StartInput::DaemonHeard),
        [],
        "it is asked once"
    );
    let answer = fixtures::proposals(&again);
    let events = start.handle(StartInput::Proposals { question, answer });
    assert_eq!(events, [], "a create does not outlive a failure");
    assert_eq!(form(&start).button, ButtonView::On("Create"));

    let (question, propose) = asked(&typed(&mut start, "#123"));
    let answer = fixtures::proposals(&propose);
    start.handle(StartInput::Proposals { question, answer });
    assert_eq!(start.handle(StartInput::DaemonHeard), []);
}

#[test]
fn a_create_before_the_proposal_makes_nothing_under_a_name_that_i_did_not_type() {
    let new = |name: &str, branch_of_it: &str| Proposal::New {
        workspace: address(&format!("platform/{name}")),
        branch: branch(branch_of_it),
        repositories: Vec::new(),
        to_clone: Vec::new(),
        starts_from: Vec::new(),
    };
    for (text, proposal, is_made) in [
        ("notes", new("notes", "notes"), true),
        ("fix/notes", new("notes", "fix/notes"), true),
        ("notes", new("notes-2", "notes-2"), false),
        ("notes", new("notes-2", "notes"), false),
        ("fix/notes", new("notes-2", "fix/notes"), false),
        (
            "Release notes",
            new("release-notes", "release-notes"),
            false,
        ),
    ] {
        let mut start = without_proposals();
        let (question, _) = asked(&typed(&mut start, text));
        create(&mut start);
        let mut events = start.handle(StartInput::Proposals {
            question,
            answer: Ok(vec![proposal.clone()]),
        });
        events.retain(|it| *it != StartEvent::PreferencesChanged);
        assert_eq!(!events.is_empty(), is_made, "`{text}`: {proposal:?}");
    }
}

/// How long it waits before it asks for the branches again, when the daemon is heard. None when it does not ask.
fn asks_the_branches_again(start: &mut StartState) -> Option<(Question, u64)> {
    match start.handle(StartInput::DaemonHeard).as_slice() {
        [] => None,
        [
            StartEvent::BranchesAsked {
                question, after, ..
            },
        ] => Some((*question, after.as_secs())),
        other => panic!("the branches alone are asked for: {other:?}"),
    }
}

#[test]
fn what_the_daemon_cannot_answer_is_asked_ever_later_and_what_it_refuses_never_again() {
    let mut start = StartState::default();
    let opened = start.handle(StartInput::Open {
        project: Some(project("platform")),
        folders: Vec::new(),
    });
    let [
        StartEvent::Opened,
        StartEvent::PlacesAsked {
            question: places, ..
        },
        StartEvent::BranchesAsked { question, .. },
    ] = opened.as_slice()
    else {
        panic!("it asks for the projects and the branches: {opened:?}");
    };
    let mut question = *question;
    start.handle(StartInput::Places {
        question: *places,
        answer: Ok(fixtures::places()),
    });

    let mut waited = Vec::new();
    for _ in 0..9 {
        let answer = Err(no_daemon());
        start.handle(StartInput::Branches { question, answer });
        let (again, after) = asks_the_branches_again(&mut start).expect("asked again");
        assert_eq!(
            asks_the_branches_again(&mut start),
            None,
            "it is waited for"
        );
        waited.push(after);
        question = again;
    }
    assert_eq!(waited, [0, 1, 2, 4, 8, 16, 32, 60, 60]);

    let reason = "there is no project `platform`".to_owned();
    let answer = Err(NoAnswer::Refused { reason });
    start.handle(StartInput::Branches { question, answer });
    for _ in 0..50 {
        assert_eq!(asks_the_branches_again(&mut start), None);
    }
    assert_eq!(form(&start).base, BaseView::NotKnown);
}

#[test]
fn a_proposal_that_is_waited_for_does_not_hold_up_what_i_type() {
    let mut start = without_proposals();
    let (mut question, _) = asked(&typed(&mut start, "login"));
    for _ in 0..2 {
        let answer = Err(no_daemon());
        start.handle(StartInput::Proposals { question, answer });
        question = asked(&start.handle(StartInput::DaemonHeard)).0;
    }
    let (_, propose) = asked(&typed(&mut start, "logins"));
    assert_eq!(propose.input, "logins");
}

#[test]
fn nothing_is_created_before_it_is_known_which_branch_it_starts_from() {
    let mut start = StartState::default();
    let opened = start.handle(StartInput::Open {
        project: Some(project("platform")),
        folders: vec![folder("0.19")],
    });
    let [
        StartEvent::Opened,
        StartEvent::PlacesAsked {
            question: places, ..
        },
        StartEvent::BranchesAsked { question, list, .. },
    ] = opened.as_slice()
    else {
        panic!("it asks for the projects and the branches: {opened:?}");
    };
    start.handle(StartInput::Places {
        question: *places,
        answer: Ok(fixtures::places()),
    });
    let failed = start.handle(StartInput::Branches {
        question: *question,
        answer: Err(no_daemon()),
    });
    assert_eq!(failed, []);
    assert_eq!(typed(&mut start, "login"), [], "nothing is proposed");
    assert_eq!(create(&mut start), []);
    assert_eq!(form(&start).base, BaseView::NotKnown);
    assert_eq!(form(&start).button, ButtonView::Off("Create"));
    let problem = form(&start).problem.as_deref();
    assert_eq!(problem, Some("No daemon answers."));

    let heard = start.handle(StartInput::DaemonHeard);
    let [StartEvent::BranchesAsked { question, .. }] = heard.as_slice() else {
        panic!("the branches are asked again: {heard:?}");
    };
    let answered = start.handle(StartInput::Branches {
        question: *question,
        answer: Ok(fixtures::branches(list)),
    });
    let (_, propose) = asked(&answered);
    assert_eq!(propose.base, Some(branch("release/0.19")));
    assert_eq!(form(&start).problem, None);
    let base = BaseView::Chosen("release/0.19".to_owned());
    assert_eq!(form(&start).base, base);
}

#[test]
fn the_dialog_says_what_a_new_branch_starts_from_when_the_base_branch_does_not() {
    let mut window = Window::in_0_19();
    window.type_in(Field::StartFrom, "login");
    let from = |window: &Window| window.form().makes.as_ref().and_then(|it| it.from.clone());
    assert_eq!(from(&window), None, "it is release/0.19 of origin in both");

    window.run(StartCommand::ToggleMenu { of: MenuOf::Base });
    window.run(StartCommand::Search {
        query: "main".to_owned(),
    });
    window.press("enter");
    assert_eq!(window.form().base, BaseView::Chosen("main".to_owned()));
    assert_eq!(
        from(&window).as_deref(),
        Some("main of origin in gizmos; your main, 2 commits ahead of origin in widgets")
    );
    window.type_in(Field::StartFrom, "fix/retry-timeout");
    assert_eq!(
        window.form().results.lines[0].under,
        "Branch in widgets (3 commits behind origin)"
    );
}

#[test]
fn without_a_project_it_says_what_one_is_and_how_i_make_one() {
    let mut start = StartState::default();
    let opened = start.handle(StartInput::Open {
        project: None,
        folders: Vec::new(),
    });
    let [StartEvent::Opened, StartEvent::PlacesAsked { question, .. }] = opened.as_slice() else {
        panic!("it opens and asks for the projects: {opened:?}");
    };
    assert_eq!(start.view(), Some(&StartView::Reading));
    let nothing = start.handle(StartInput::Places {
        question: *question,
        answer: Ok(Places::default()),
    });
    assert_eq!(nothing, []);
    let Some(StartView::NoProject(says)) = start.view() else {
        panic!("it says that there is no project: {:?}", start.view());
    };
    let command = says.command.clone();
    assert!(
        command.starts_with("komrade factory add acme && komrade project add "),
        "{command}"
    );
    let copy = StartInput::Command(StartCommand::CopyCommand);
    let text = command;
    assert_eq!(start.handle(copy), [StartEvent::Copied { text }]);
    let create = StartInput::Command(StartCommand::Create);
    assert_eq!(start.handle(create), []);
}

#[test]
fn a_machine_with_a_factory_and_no_project_is_told_to_make_one_in_it() {
    let mut start = StartState::default();
    let opened = start.handle(StartInput::Open {
        project: None,
        folders: Vec::new(),
    });
    let Some(StartEvent::PlacesAsked { question, .. }) = opened.last() else {
        panic!("it asks for the projects: {opened:?}");
    };
    start.handle(StartInput::Places {
        question: *question,
        answer: Ok(Places {
            factories: vec!["home".parse().unwrap()],
            projects: Vec::new(),
        }),
    });
    let Some(StartView::NoProject(says)) = start.view() else {
        panic!("it says that there is no project: {:?}", start.view());
    };
    let command = &says.command;
    assert!(
        command.starts_with("komrade project add gadgets --factory home "),
        "{command}"
    );
}

#[test]
fn the_projects_are_listed_under_their_factories_which_find_them_too() {
    let project = |name: &str, factory: &str| ProjectPlace {
        name: name.parse().unwrap(),
        factory: factory.parse().unwrap(),
        repositories: Vec::new(),
        default_repositories: Vec::new(),
        folders: std::collections::BTreeSet::new(),
    };
    let mut start = StartState::default();
    let opened = start.handle(StartInput::Open {
        project: None,
        folders: Vec::new(),
    });
    let Some(StartEvent::PlacesAsked { question, .. }) = opened.last() else {
        panic!("it asks for the projects: {opened:?}");
    };
    start.handle(StartInput::Places {
        question: *question,
        answer: Ok(Places {
            factories: vec!["acme".parse().unwrap(), "home".parse().unwrap()],
            projects: vec![
                project("gadgets", "acme"),
                project("notes", "home"),
                project("platform", "acme"),
            ],
        }),
    });
    let listed = |start: &StartState| -> Vec<(Option<String>, String)> {
        let menu = form(start).menu.as_ref().expect("a list is open");
        let lines = menu.lines.iter();
        lines
            .map(|it| (it.heading.clone(), it.label.clone()))
            .collect()
    };
    let line = |heading: Option<&str>, label: &str| (heading.map(str::to_owned), label.to_owned());

    let project = MenuOf::Project;
    start.handle(StartInput::Command(StartCommand::ToggleMenu {
        of: project,
    }));
    assert_eq!(
        listed(&start),
        [
            line(Some("acme"), "gadgets"),
            line(None, "platform"),
            line(Some("home"), "notes"),
        ]
    );
    let query = "home".to_owned();
    start.handle(StartInput::Command(StartCommand::Search { query }));
    assert_eq!(listed(&start), [line(Some("home"), "notes")]);
}

#[test]
fn a_daemon_that_does_not_answer_is_no_missing_project() {
    let mut start = StartState::default();
    let opened = start.handle(StartInput::Open {
        project: None,
        folders: Vec::new(),
    });
    let Some(StartEvent::PlacesAsked { question, .. }) = opened.last() else {
        panic!("it asks for the projects: {opened:?}");
    };
    start.handle(StartInput::Places {
        question: *question,
        answer: Err("no daemon answers".to_owned()),
    });
    assert_eq!(
        start.view(),
        Some(&StartView::Unavailable {
            reason: "No daemon answers.".to_owned()
        })
    );
}

#[test]
fn at_a_project_that_is_gone_it_opens_at_the_first_one() {
    let mut window = Window::default();
    window.open(Some("sprockets"), &["0.19"]);
    assert_eq!(window.form().project, "gadgets");
}

#[test]
fn another_folder_starts_from_its_own_branch_and_keeps_what_i_typed() {
    let mut window = Window::in_0_19();
    window.type_in(Field::StartFrom, "login");
    window.run(StartCommand::ToggleMenu { of: MenuOf::Base });
    window.run(StartCommand::Search {
        query: "retry".to_owned(),
    });
    assert_eq!(window.lines(), ["fix/retry-timeout"]);
    window.press("enter");
    assert_eq!(
        window.form().base,
        BaseView::Chosen("fix/retry-timeout".to_owned())
    );

    window.choose("platform/0.20");
    let form = window.form();
    assert_eq!(form.project, "platform/0.20");
    assert_eq!(form.base, BaseView::Chosen("default branch".to_owned()));
    assert_eq!(form.input, "login");
    let makes = form.makes.as_ref().expect("a workspace to make");
    assert_eq!(makes.workspace, "platform/0.20/login");
}

#[test]
fn the_list_has_every_project_with_its_folders_below_it_each_as_its_whole_path() {
    let mut window = Window::in_0_19();
    window.look_for("");
    let menu = window.form().menu.as_ref().expect("the list is open");
    assert_eq!(menu.asks, "Search, or name a new folder");
    let lines: Vec<_> = menu
        .lines
        .iter()
        .map(|it| (it.label.as_str(), it.symbol, it.is_chosen))
        .collect();
    let folder = Some(Symbol::Folder);
    assert_eq!(
        lines,
        [
            ("gadgets", None, false),
            ("platform", None, false),
            ("platform/0.19", folder, true),
            ("platform/0.20", folder, false),
            ("platform/0.20/fixes", folder, false),
        ]
    );
}

#[test]
fn a_project_alone_means_no_folder() {
    let mut window = Window::in_0_19();
    window.type_in(Field::StartFrom, "login");
    window.choose("platform");
    assert_eq!(window.form().project, "platform");
    assert_eq!(
        window.form().base,
        BaseView::Chosen("default branch".to_owned())
    );
    let (_, start, _) = window.create();
    assert_eq!(start.folders, Vec::<FolderName>::new());
}

/// The lines under "New folder" for `query`.
fn new_folders(window: &mut Window, query: &str) -> Vec<String> {
    window.look_for(query);
    let menu = window.form().menu.as_ref().expect("the list is open");
    let new = menu
        .lines
        .iter()
        .skip_while(|it| it.heading.as_deref() != Some("New folder"))
        .map(|it| it.label.clone())
        .collect();
    window.press("escape");
    new
}

#[test]
fn a_folder_that_is_not_there_is_made_by_typing_its_name() {
    let mut window = Window::default();
    window.open(Some("gadgets"), &[]);
    assert_eq!(new_folders(&mut window, "0.21"), ["gadgets/0.21"]);
    assert_eq!(new_folders(&mut window, "platform/0.21"), ["platform/0.21"]);
    assert_eq!(
        new_folders(&mut window, " my ideas/ "),
        ["gadgets/my-ideas"]
    );
    assert_eq!(new_folders(&mut window, "0.20"), ["gadgets/0.20"]);
    assert_eq!(
        new_folders(&mut window, "platform/0.20"),
        [""; 0],
        "it is there"
    );
    assert_eq!(
        new_folders(&mut window, "plat"),
        [""; 0],
        "it may become a project"
    );
    assert_eq!(
        new_folders(&mut window, "acm"),
        [""; 0],
        "it may become a factory"
    );
    assert_eq!(new_folders(&mut window, "platform/"), [""; 0]);

    window.look_for("platform/0.21");
    assert_eq!(window.lines(), ["platform/0.21"]);
    window.press("enter");
    assert_eq!(window.form().project, "platform/0.21");
    assert_eq!(window.form().field, Field::StartFrom);
    window.type_in(Field::StartFrom, "login");
    let (_, start, _) = window.create();
    assert_eq!(start.project, project("platform"));
    assert_eq!(start.folders, [folder("0.21")]);
}

#[test]
fn a_folder_that_can_not_be_made_says_why() {
    let mut window = Window::in_0_19();
    window.look_for("Ideas");
    assert_eq!(window.lines(), [""; 0]);
    let menu = window.form().menu.as_ref().expect("the list is open");
    let note = menu.note.as_deref().expect("why there is none");
    assert!(note.starts_with("a folder name starts with"), "{note}");
}

#[test]
fn a_project_is_found_by_the_name_of_a_repository_of_it() {
    let mut window = Window::default();
    window.open(Some("gadgets"), &[]);
    window.look_for("widg");
    assert_eq!(window.lines()[0], "platform");
    window.press("enter");
    assert_eq!(window.form().project, "platform");
}

/// The dialog in `folder` of `platform`, whose new workspaces take the repository `default` alone.
fn taking_one_alone(folder: &str, default: &str) -> StartState {
    let mut start = StartState::default();
    let mut inputs = vec![StartInput::Open {
        project: Some(project("platform")),
        folders: vec![self::folder(folder)],
    }];
    while let Some(input) = inputs.pop() {
        for event in start.handle(input) {
            match event {
                StartEvent::PlacesAsked { question, .. } => {
                    let mut places = fixtures::places();
                    for place in &mut places.projects {
                        let all = place.repositories.iter();
                        place.default_repositories =
                            all.filter(|it| it.name() == default).cloned().collect();
                    }
                    inputs.push(StartInput::Places {
                        question,
                        answer: Ok(places),
                    });
                }
                StartEvent::BranchesAsked { question, list, .. } => {
                    let mut branches = fixtures::branches(&list);
                    // The release was made in `gizmos` alone.
                    for it in &mut branches.repositories {
                        if it.repository.name() == "widgets" {
                            it.branches.remove(&branch("release/0.19"));
                        }
                    }
                    inputs.push(StartInput::Branches {
                        question,
                        answer: Ok(branches),
                    });
                }
                _ => {}
            }
        }
    }
    start
}

#[test]
fn it_starts_from_a_branch_that_a_repository_of_the_default_set_has() {
    let with_the_release = taking_one_alone("0.19", "gizmos");
    let without = taking_one_alone("0.19", "widgets");
    let base = |start: &StartState| form(start).base.clone();
    let chosen = |name: &str| BaseView::Chosen(name.to_owned());
    assert_eq!(base(&with_the_release), chosen("release/0.19"));
    assert_eq!(base(&without), chosen("default branch"));

    let mut start = without;
    start.handle(StartInput::Command(StartCommand::ToggleMenu {
        of: MenuOf::Base,
    }));
    let menu = form(&start).menu.as_ref().expect("the list is open");
    let listed: Vec<&str> = menu.lines.iter().map(|it| it.label.as_str()).collect();
    assert_eq!(
        listed,
        [
            "default branch",
            "fix/retry-timeout",
            "main",
            "release/0.18"
        ],
        "those of `gizmos` are no start for `widgets`"
    );
}

#[test]
fn it_names_no_repository_when_it_asks_what_would_be_made() {
    let mut start = without_proposals();
    let (_, propose) = asked(&typed(&mut start, "login"));
    assert_eq!(propose.repositories, []);
}

#[test]
fn the_next_dialog_starts_with_the_session_and_the_command_of_the_last_one() {
    let mut window = Window::in_0_19();
    window.type_in(Field::StartFrom, "login");
    window.choose_session("Command");
    assert_eq!(window.form().field, Field::Command);
    window.said();
    window.press("cmd-enter");
    assert_eq!(window.said(), [], "it is not said which command");
    let problem = window.form().problem.as_deref();
    assert!(problem.is_some_and(|it| it.contains("no command yet")));

    window.type_in(Field::Command, "npm run dev\nrm notes");
    window.press("cmd-enter");
    assert_eq!(window.said(), [], "it is more than one line");
    let problem = window.form().problem.as_deref();
    assert!(problem.is_some_and(|it| it.contains("one line")));

    window.type_in(Field::Command, " npm run dev ");
    assert_eq!(window.form().problem, None);
    window.press("cmd-enter");
    let said = window.said();
    assert_eq!(said.first(), Some(&StartEvent::PreferencesChanged));
    let runs = SessionRuns::Command {
        command: CommandLine::new("npm run dev").unwrap(),
    };
    assert!(
        matches!(&said[1..], [StartEvent::WorkspaceAsked { session, .. }] if *session == Some(runs.clone())),
        "{said:?}"
    );
    window.press("escape");

    window.open(Some("gadgets"), &[]);
    window.type_in(Field::StartFrom, "logout");
    let (.., session) = window.create();
    assert_eq!(session, Some(runs));
    window.press("escape");

    window.open(Some("gadgets"), &[]);
    window.choose_session("No session");
    assert_eq!(window.form().command, None);
    window.type_in(Field::StartFrom, "signup");
    let (.., session) = window.create();
    assert_eq!(session, None);
    window.press("escape");
    assert_eq!(window.start.preferences().session, FirstSession::None);

    window.open(Some("gadgets"), &[]);
    window.choose_session("Command");
    let command = window.form().command.as_ref().expect("its field");
    assert_eq!(command.command, "npm run dev", "the last one is filled in");
}

#[test]
fn a_name_of_my_own_is_under_advanced_and_decides_nothing_once_that_is_hidden() {
    let mut window = Window::in_0_19();
    window.type_in(Field::StartFrom, "Partition metrics");
    window.run(StartCommand::ToggleAdvanced);
    assert_eq!(window.form().field, Field::Name);
    let advanced = window.form().advanced.as_ref().expect("it is shown");
    assert_eq!(advanced.proposed_name, "partition-metrics");

    window.type_in(Field::Name, "metrics");
    window.type_in(Field::Branch, "feat/metrics");
    let makes = window.form().makes.as_ref().expect("a workspace to make");
    assert_eq!(makes.workspace, "platform/0.19/metrics");
    assert_eq!(makes.branch, "feat/metrics");

    window.type_in(Field::Name, "Not A Name");
    assert_eq!(window.form().makes, None);
    assert!(window.form().results.note.is_some(), "it says why");

    window.run(StartCommand::ToggleAdvanced);
    let makes = window.form().makes.as_ref().expect("a workspace to make");
    assert_eq!(makes.workspace, "platform/0.19/partition-metrics");
    assert_eq!(makes.branch, "partition-metrics");
}

#[test]
fn a_refusal_keeps_what_i_typed_and_is_gone_when_i_change_it() {
    let (mut window, question) = making("login");
    let reason = "the disk is full".to_owned();
    window.end(question, Outcome::NotMade { reason });
    let form = window.form();
    assert_eq!(form.input, "login");
    assert_eq!(form.problem.as_deref(), Some("The disk is full."));
    assert_eq!(
        form.button,
        ButtonView::On("Create"),
        "it can be tried again"
    );

    window.type_in(Field::StartFrom, "logins");
    assert_eq!(window.form().problem, None);
}

#[test]
fn everything_made_closes_the_dialog_and_goes_to_the_workspace() {
    let (mut window, question) = making("login");
    let workspace = address("platform/0.19/login");
    window.end(
        question,
        Outcome::Made {
            workspace: workspace.clone(),
            session: Some(SessionId::from("a1b2c3d4")),
        },
    );
    assert_eq!(
        window.said(),
        [
            StartEvent::Closed,
            StartEvent::WorkspaceChosen {
                workspace,
                session: Some(SessionId::from("a1b2c3d4")),
            }
        ]
    );
}

#[test]
fn a_session_that_did_not_start_is_started_again_and_the_workspace_is_not_made_twice() {
    let mut window = Window::in_0_19();
    window.type_in(Field::StartFrom, "login");
    window.choose_session("Command");
    window.type_in(Field::Command, "npm run dev");
    let (question, start, session) = window.create();
    let outcome = Creating::SessionNotStarted.outcome(&start, session.as_ref());
    window.end(question, outcome.expect("it is answered"));

    let half_way = window.form().half_way.as_ref().expect("what is there");
    assert_eq!(
        half_way.title,
        "platform/0.19/login is made, and its session did not start"
    );
    assert_eq!(half_way.second_button, Some("Open workspace"));
    window.type_in(Field::StartFrom, "another one");
    assert_eq!(window.form().input, "login", "it is no longer filled in");

    window.press("cmd-enter");
    let said = window.said();
    let [
        StartEvent::SessionAsked {
            question,
            workspace,
            directory,
            runs,
        },
    ] = said.as_slice()
    else {
        panic!("only its session is asked for: {said:?}");
    };
    assert_eq!(*workspace, address("platform/0.19/login"));
    let command = CommandLine::new("npm run dev").unwrap();
    assert_eq!(*runs, SessionRuns::Command { command });
    assert_eq!(directory.to_str(), Some("/work/platform/0.19/login"));

    let made = Outcome::Made {
        workspace: workspace.clone(),
        session: Some(SessionId::from("a1b2c3d4")),
    };
    window.end(*question, made);
    assert_eq!(window.start.view(), None);
}

#[test]
fn after_any_other_failure_half_way_the_button_goes_to_the_workspace() {
    let workspace = || address("platform/0.19/login");
    let reason = || "the disk is full".to_owned();
    let session = || SessionId::from("a1b2c3d4");
    for (outcome, comes) in [
        Outcome::Unfinished {
            workspace: workspace(),
            reason: reason(),
        },
        Outcome::SessionNotStarted {
            workspace: workspace(),
            directory: None,
            reason: reason(),
        },
        Outcome::SessionNotAnswered {
            workspace: workspace(),
            reason: reason(),
        },
    ]
    .map(|outcome| (outcome, None))
    .into_iter()
    .chain([(
        Outcome::CommandNotStarted {
            workspace: workspace(),
            session: session(),
            reason: reason(),
        },
        Some(session()),
    )]) {
        let (mut window, question) = making("login");
        window.end(question, outcome.clone());
        assert_eq!(window.form().button, ButtonView::On("Open workspace"));
        window.press("cmd-enter");
        assert_eq!(
            window.said(),
            [
                StartEvent::Closed,
                StartEvent::WorkspaceChosen {
                    workspace: workspace(),
                    session: comes,
                }
            ],
            "{outcome:?}"
        );
    }
}

#[test]
fn a_dialog_that_i_close_goes_on_making_and_a_toast_says_only_what_went_wrong() {
    let (mut window, question) = making("login");
    window.press("escape");
    assert_eq!(window.said(), [StartEvent::Closed]);
    window.open(Some("platform"), &[]);
    window.said();
    let reason = "the disk is full".to_owned();
    window.end(question, Outcome::NotMade { reason });
    let said = window.said();
    let [StartEvent::Say(toast)] = said.as_slice() else {
        panic!("a toast says it: {said:?}");
    };
    assert_eq!(toast.title, "platform/0.19/login was not made");
    assert_eq!(toast.reason, "The disk is full.");
    assert_eq!(window.form().problem, None, "this dialog is about another");

    let (mut window, question) = making("login");
    window.press("escape");
    window.said();
    let workspace = address("platform/0.19/login");
    let session = Some(SessionId::from("a1b2c3d4"));
    window.end(question, Outcome::Made { workspace, session });
    assert_eq!(window.said(), []);
}

#[test]
fn tab_goes_round_the_fields_and_escape_closes_the_list_before_the_dialog() {
    let mut window = Window::in_0_19();
    let mut fields = Vec::new();
    for _ in 0..5 {
        window.press("tab");
        fields.push(window.form().field);
    }
    assert_eq!(
        fields,
        [
            Field::Session,
            Field::Advanced,
            Field::Project,
            Field::Base,
            Field::StartFrom,
        ]
    );
    window.press("shift-tab");
    assert_eq!(window.form().field, Field::Base);

    window.press("enter");
    assert!(window.form().menu.is_some());
    window.press("escape");
    assert_eq!(window.form().menu, None);
    window.press("escape");
    assert_eq!(window.start.view(), None);
    assert_eq!(window.start.command_for("escape"), None, "it has no keys");
}

#[test]
fn only_going_up_and_down_goes_on_while_i_hold_the_key() {
    let window = Window::in_0_19();
    for (key, goes_on) in [
        ("down", true),
        ("up", true),
        ("enter", false),
        ("cmd-enter", false),
        ("escape", false),
    ] {
        let command = window.start.command_for(key).expect("it does something");
        assert_eq!(repeats(&command), goes_on, "{key}");
    }
}
