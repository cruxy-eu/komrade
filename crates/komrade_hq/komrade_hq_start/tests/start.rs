//! The dialog as the window drives it: what I do, what it asks of the daemon, and what comes back.

use komrade_hq_start::fixtures::{self, Creating};
use komrade_hq_start::{
    BaseView, BesideView, ButtonView, Field, FirstSession, FoldersAre, FormView, MenuOf, Model,
    NoAnswer, Outcome, Places, ProjectPlace, Question, SessionsView, Setting, StartCommand,
    StartEvent, StartInput, StartState, StartView, Symbol, Told, repeats,
};
use komrade_kernel::{BranchName, FolderName, ProjectName, SessionId, WorkspaceAddress};
use komrade_review_api::ItemText;
use komrade_sessions_api::{AgentCli, AgentToStart, CommandLine, FirstMessage, ModelName};
use komrade_start_api::Runs;
use komrade_workspaces_api::{
    AskForge, Proposal, Proposals, ProposeWorkspace, StartOn, StartWorkspace, StartWorkspaceError,
};

fn project(name: &str) -> ProjectName {
    name.parse().unwrap()
}

fn folder(name: &str) -> FolderName {
    name.parse().unwrap()
}

fn branch(name: &str) -> BranchName {
    BranchName::new(name).unwrap()
}

/// Claude, as it is asked for.
fn claude(model: Option<&str>, message: Option<&str>) -> AgentToStart {
    AgentToStart {
        cli: AgentCli::Claude,
        model: model.map(|it| ModelName::new(it).unwrap()),
        message: message.map(|it| FirstMessage::new(it).unwrap()),
    }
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
                    StartEvent::ItemTextAsked { question, .. } => {
                        inputs.push(StartInput::ItemText {
                            question,
                            answer: Ok(ItemText::new("It fails after a minute.")),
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
    fn create(&mut self) -> (Question, StartWorkspace, Option<Runs>) {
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

    fn choose_session(&mut self, session: FirstSession) {
        self.run(StartCommand::ChooseSession { session });
        self.press("enter");
    }

    fn type_a_command(&mut self, text: &str) {
        let text = text.to_owned();
        self.run(StartCommand::TypeCommand { text });
    }

    /// The agent of the workspace that is created now.
    fn create_with_an_agent(&mut self) -> AgentToStart {
        match self.create() {
            (.., Some(Runs::Agent { agent })) => agent,
            (.., other) => panic!("an agent starts, and not {other:?}"),
        }
    }

    fn sessions(&self) -> &SessionsView {
        let sessions = self.form().sessions.as_ref();
        sessions.expect("the list of the sessions is open")
    }

    /// The settings of the agent in the open list: `[x]` is chosen, and `>` where the keys are.
    fn settings(&self) -> Vec<String> {
        let BesideView::Agent(settings) = &self.sessions().beside else {
            panic!("an agent is chosen");
        };
        let said = settings.iter().map(|(_, line)| {
            let at = if line.is_at { "> " } else { "" };
            match line.is_chosen {
                true => format!("{at}[{}]", line.label),
                false => format!("{at}{}", line.label),
            }
        });
        said.collect()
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
    let agent = claude(None, Some("Partition metrics"));
    assert_eq!(session, Some(Runs::Agent { agent }));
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
    (start, without_the_forges(events))
}

/// `events` without the question to the forges which titles have the words that I typed.
fn without_the_forges(mut events: Vec<StartEvent>) -> Vec<StartEvent> {
    events.retain(|it| {
        !matches!(it, StartEvent::ProposalsAsked { propose, after, .. }
            if propose.ask == AskForge::IfOn && !after.is_zero())
    });
    events
}

#[test]
fn a_create_before_the_proposal_is_done_when_that_is_what_i_typed() {
    let new = StartOn::New(branch("login"));
    let there = StartOn::Existing(branch("feat/live-tail"));
    for (text, on) in [("login", new), ("feat/live-tail", there)] {
        let press_again = |start: &mut StartState| assert_eq!(create(start), []);
        let (mut start, events) = created_early(text, press_again);
        let [StartEvent::WorkspaceAsked { start: made, .. }] = events.as_slice() else {
            panic!("`{text}` is made: {events:?}");
        };
        assert_eq!(made.branch, Some(on));
        assert_eq!(form(&start).button, ButtonView::Running("Creating…"));
        assert_eq!(create(&mut start), [], "one is being made");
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
    assert_eq!(without_the_forges(events), []);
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
    let events = start.handle(StartInput::Proposals { question, answer });
    assert_eq!(without_the_forges(events), []);
    assert_eq!(form(&start).button, ButtonView::On("Create"));

    let mut start = without_proposals();
    let (question, propose) = asked(&typed(&mut start, "login"));
    create(&mut start);
    start.handle(StartInput::Command(StartCommand::Close));
    let answer = fixtures::proposals(&propose);
    assert_eq!(start.handle(StartInput::Proposals { question, answer }), []);
}

/// Hands `start` the answer of the fixtures to the one question in `events`.
fn answer_from_the_fixtures(start: &mut StartState, events: &[StartEvent]) -> Vec<StartEvent> {
    let (question, propose) = asked(events);
    let answer = fixtures::proposals(&propose);
    start.handle(StartInput::Proposals { question, answer })
}

#[test]
fn words_of_a_title_find_what_is_known_at_once_and_the_rest_on_the_forge_when_i_stop_typing() {
    let mut start = without_proposals();
    let at_once = typed(&mut start, "after a");
    assert_eq!(asked(&at_once).1.ask, AskForge::Known);
    let then = answer_from_the_fixtures(&mut start, &at_once);
    let known = [
        "> New workspace “after-a”",
        "fix(client): retry after a timeout",
    ];
    assert_eq!(titles(form(&start)), known);

    let [StartEvent::ProposalsAsked { propose, after, .. }] = then.as_slice() else {
        panic!("the forge is asked: {then:?}");
    };
    assert_eq!((propose.ask, after.as_millis()), (AskForge::IfOn, 600));
    assert_eq!(answer_from_the_fixtures(&mut start, &then), []);
    let all = [
        "> New workspace “after-a”",
        "fix(client): retry after a timeout",
        "Live tail stops after a while",
    ];
    assert_eq!(titles(form(&start)), all);
    assert_eq!(form(&start).results.which_one, None, "it is no number");

    for _ in 0..2 {
        start.handle(StartInput::Command(StartCommand::Next));
    }
    assert_eq!(form(&start).results.lines[2].symbol, Symbol::Issue);
    let makes = form(&start).makes.as_ref().expect("a workspace to make");
    assert_eq!(makes.branch, "12-live-tail-stops-after-a-while");
    assert_eq!(makes.in_repositories, "new in gizmos");
}

#[test]
fn a_forge_is_asked_about_the_last_words_alone_and_about_none_that_are_too_short() {
    let mut start = without_proposals();
    let short = typed(&mut start, "af");
    assert_eq!(answer_from_the_fixtures(&mut start, &short), []);

    let first = typed(&mut start, "after");
    let of_the_first = answer_from_the_fixtures(&mut start, &first);
    let second = typed(&mut start, "after a");
    assert_eq!(asked(&second).1.ask, AskForge::Known, "it is not held up");
    assert_eq!(answer_from_the_fixtures(&mut start, &of_the_first), []);
    assert_eq!(form(&start).makes, None, "the first is not shown");
    answer_from_the_fixtures(&mut start, &second);
    let makes = form(&start).makes.as_ref().expect("a workspace to make");
    assert_eq!(makes.branch, "after-a");
}

#[test]
fn a_late_answer_of_a_forge_takes_no_line_away_that_i_went_to_and_a_failure_none_at_all() {
    let of = |ask, input: &str| {
        let (_, propose) = asked(&typed(&mut without_proposals(), input));
        fixtures::proposals(&ProposeWorkspace { ask, ..propose }).expect("proposed")
    };
    let known = of(AskForge::Known, "after a");
    let without_mine = of(AskForge::Known, "login");
    for (answer, goes_down) in [
        (Ok(without_mine.clone()), true),
        (Err(no_daemon()), false),
        (Err(no_daemon()), true),
    ] {
        let mut start = without_proposals();
        let (question, _) = asked(&typed(&mut start, "after a"));
        let answer_at_once = Ok(known.clone());
        let then = start.handle(StartInput::Proposals {
            question,
            answer: answer_at_once,
        });
        if goes_down {
            start.handle(StartInput::Command(StartCommand::Next));
        }
        let before = titles(form(&start));
        let (question, _) = asked(&then);
        let events = start.handle(StartInput::Proposals { question, answer });
        assert_eq!(events, [], "it is not asked again");
        assert_eq!(titles(form(&start)), before);
    }
}

/// The first question about `text` is answered with `known`, and the one to the forges after that with `found`.
fn answered_twice(
    text: &str,
    known: Result<Proposals, NoAnswer>,
    between: impl FnOnce(&mut StartState),
    found: Result<Proposals, NoAnswer>,
) -> StartState {
    let mut start = without_proposals();
    let (question, _) = asked(&typed(&mut start, text));
    let answer = known;
    let then = start.handle(StartInput::Proposals { question, answer });
    let (question, propose) = asked(&then);
    assert_eq!(propose.ask, AskForge::IfOn);
    between(&mut start);
    let answer = found;
    assert_eq!(start.handle(StartInput::Proposals { question, answer }), []);
    start
}

/// The answer about words that git takes no branch of, with what is only like them.
fn only_like(proposals: &[Proposal]) -> Proposals {
    let reason = "git takes no such branch".to_owned();
    Proposals {
        proposals: proposals.to_vec(),
        refused: Some(Box::new(StartWorkspaceError::NoBranchName { reason })),
    }
}

/// What the fixtures have under `words` without the name that those are.
fn items_under(words: &str) -> Vec<Proposal> {
    let (_, propose) = asked(&typed(&mut without_proposals(), words));
    let ask = AskForge::IfOn;
    let found = fixtures::proposals(&ProposeWorkspace { ask, ..propose }).expect("proposed");
    let mut found = found.proposals;
    found.retain(|it| it.item().is_some());
    found
}

#[test]
fn words_that_are_no_name_are_looked_for_and_nothing_is_started_that_i_did_not_choose() {
    let refused = || {
        let reason = "git takes no such branch".to_owned();
        Err(NoAnswer::Refused { reason })
    };
    let found = items_under("after a");
    assert_eq!(found.len(), 2);

    let mut start = answered_twice("panic:", refused(), |_| {}, Ok(only_like(&found)));
    let lines = [
        "fix(client): retry after a timeout",
        "Live tail stops after a while",
    ];
    assert_eq!(titles(form(&start)), lines);
    let note = form(&start).results.note.as_deref();
    assert_eq!(note, Some("Git takes no such branch."));
    assert_eq!(form(&start).button, ButtonView::Off("Create"));
    assert_eq!(create(&mut start), []);
    start.handle(StartInput::Command(StartCommand::Next));
    assert_eq!(form(&start).button, ButtonView::On("Create"));
    assert_eq!(form(&start).results.note, None);

    let one = answered_twice("panic:", refused(), |_| {}, Ok(only_like(&found[1..])));
    assert_eq!(titles(form(&one)), ["Live tail stops after a while"]);
    assert_eq!(form(&one).button, ButtonView::Off("Create"));

    let none = answered_twice("panic:", refused(), |_| {}, refused());
    let note = form(&none).results.note.as_deref();
    assert_eq!(note, Some("Git takes no such branch."));
    let silent = answered_twice("panic:", refused(), |_| {}, Err(no_daemon()));
    assert_eq!(form(&silent).results, form(&none).results);
}

#[test]
fn a_workspace_or_a_branch_that_is_only_like_words_that_were_refused_waits_until_i_go_to_it() {
    let open = Proposal::Open {
        workspace: address("platform/panic-in-the-parser"),
        branch: None,
    };
    let checkout = Proposal::Checkout {
        workspace: address("platform/panic"),
        branch: branch("fix/panic"),
        repositories: Vec::new(),
        to_clone: Vec::new(),
        stands: Vec::new(),
    };
    for (alike, button) in [(open, "Open workspace"), (checkout, "Create")] {
        let alike = only_like(&[alike]);
        let pressed = |start: &mut StartState| assert_eq!(create(start), []);
        let mut start = answered_twice("panic:", Ok(alike.clone()), pressed, Ok(alike));
        assert_eq!(form(&start).results.lines.len(), 1);
        assert!(!form(&start).results.lines[0].is_chosen);
        let note = form(&start).results.note.as_deref();
        assert_eq!(note, Some("Git takes no such branch."));
        assert_eq!(form(&start).makes, None);
        assert_eq!(form(&start).button, ButtonView::Off("Create"));
        assert_eq!(create(&mut start), []);

        start.handle(StartInput::Command(StartCommand::ChooseProposal { at: 0 }));
        assert_eq!(form(&start).results.note, None);
        assert_eq!(form(&start).button, ButtonView::On(button));
        assert_ne!(create(&mut start), []);
    }

    let mut early = without_proposals();
    let (question, _) = asked(&typed(&mut early, "panic:"));
    create(&mut early);
    let alike = Proposal::Open {
        workspace: address("platform/panic-in-the-parser"),
        branch: None,
    };
    let answer = Ok(only_like(&[alike]));
    let events = early.handle(StartInput::Proposals { question, answer });
    assert_eq!(without_the_forges(events), []);
    assert_eq!(form(&early).button, ButtonView::Off("Create"));
}

#[test]
fn the_item_of_a_number_stays_for_words_only_when_i_went_to_it() {
    for goes_to_it in [false, true] {
        let mut start = without_proposals();
        let waits = typed(&mut start, "#34");
        answer_from_the_fixtures(&mut start, &waits);
        assert_eq!(
            titles(form(&start)),
            ["> fix(client): retry after a timeout"]
        );
        if goes_to_it {
            start.handle(StartInput::Command(StartCommand::Next));
        }

        let at_once = typed(&mut start, "after a");
        answer_from_the_fixtures(&mut start, &at_once);

        let lines = match goes_to_it {
            true => [
                "New workspace “after-a”",
                "> fix(client): retry after a timeout",
            ],
            false => [
                "> New workspace “after-a”",
                "fix(client): retry after a timeout",
            ],
        };
        assert_eq!(titles(form(&start)), lines);
    }
}

#[test]
fn an_item_that_i_went_to_is_forgotten_once_i_empty_the_field() {
    for empty in ["", " "] {
        let mut start = without_proposals();
        let waits = typed(&mut start, "#34");
        answer_from_the_fixtures(&mut start, &waits);
        start.handle(StartInput::Command(StartCommand::Next));
        typed(&mut start, empty);
        assert_eq!(form(&start).makes, None);

        let at_once = typed(&mut start, "after a");
        assert_eq!(form(&start).results.lines, [], "nothing of before is left");
        answer_from_the_fixtures(&mut start, &at_once);

        let lines = [
            "> New workspace “after-a”",
            "fix(client): retry after a timeout",
        ];
        assert_eq!(titles(form(&start)), lines);
    }
}

#[test]
fn with_a_name_alone_the_line_that_i_went_to_stays_and_no_line_goes_while_i_type() {
    let mut start = without_proposals();
    let waits = named(&mut start, "scratch");
    answer_from_the_fixtures(&mut start, &waits);
    start.handle(StartInput::Command(StartCommand::Next));
    let lines = titles(form(&start));
    assert_eq!(lines.len(), 2);
    assert!(lines[1].starts_with("> "), "{lines:?}");

    assert_eq!(named(&mut start, "scratch "), []);
    assert_eq!(typed(&mut start, " "), [], "it was empty before");
    assert_eq!(titles(form(&start)), lines);
    let makes = form(&start).makes.as_ref().expect("still the one I chose");
    assert_eq!(makes.workspace, "platform/scratch-2");

    named(&mut start, "scratchy");
    assert_eq!(titles(form(&start)), lines, "nothing flickers");
    start.handle(StartInput::Command(StartCommand::Type {
        field: Field::Branch,
        text: "fix/scratch".to_owned(),
    }));
    assert_eq!(titles(form(&start)), lines, "nothing flickers");
}

#[test]
fn the_first_line_stays_too_when_i_went_to_it_and_it_is_an_item() {
    let found = items_under("after a");
    let goes_to_it = |start: &mut StartState| {
        start.handle(StartInput::Command(StartCommand::Next));
    };
    let known = Ok(only_like(&found[..1]));
    let found = Ok(only_like(&found[1..]));

    let start = answered_twice("panic:", known, goes_to_it, found);

    assert_eq!(
        titles(form(&start)),
        ["> fix(client): retry after a timeout"]
    );
}

#[test]
fn a_dialog_that_i_close_asks_nothing_any_more() {
    let mut start = without_proposals();
    let at_once = typed(&mut start, "login");
    let then = answer_from_the_fixtures(&mut start, &at_once);
    assert_eq!(asked(&then).1.ask, AskForge::IfOn);
    assert_eq!(
        start.handle(StartInput::Command(StartCommand::Close)),
        [StartEvent::ProposalsDropped, StartEvent::Closed]
    );

    let mut start = without_proposals();
    assert_eq!(
        start.handle(StartInput::Command(StartCommand::Close)),
        [StartEvent::Closed],
        "nothing was asked"
    );
}

#[test]
fn a_field_that_i_empty_asks_nothing_any_more_and_the_same_words_are_asked_about_again() {
    for text in ["#12", "login"] {
        let mut start = without_proposals();
        let questions = |start: &mut StartState| {
            let at_once = typed(start, text);
            let (_, first) = asked(&at_once);
            if text != "login" {
                return (first.clone(), first);
            }
            let then = answer_from_the_fixtures(start, &at_once);
            (first, asked(&then).1)
        };
        let (first, last) = questions(&mut start);
        assert_eq!(last.ask, AskForge::IfOn);

        assert_eq!(typed(&mut start, ""), [StartEvent::ProposalsDropped]);
        assert_eq!(typed(&mut start, " "), [], "it is dropped once");
        assert_eq!(questions(&mut start), (first, last), "from the start again");
    }
}

#[test]
fn what_i_create_while_a_forge_is_asked_is_what_i_saw() {
    let mut start = without_proposals();
    let at_once = typed(&mut start, "login");
    let then = answer_from_the_fixtures(&mut start, &at_once);
    let made = create(&mut start);
    let made: Vec<_> = made
        .into_iter()
        .filter(|it| *it != StartEvent::PreferencesChanged)
        .collect();
    assert!(
        matches!(
            made.as_slice(),
            [
                StartEvent::ProposalsDropped,
                StartEvent::WorkspaceAsked { .. }
            ]
        ),
        "{made:?}"
    );
    assert_eq!(answer_from_the_fixtures(&mut start, &then), []);
    assert_eq!(form(&start).button, ButtonView::Running("Creating…"));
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
    let events = without_the_forges(events);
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
            answer: Ok(Proposals {
                proposals: vec![proposal.clone()],
                refused: None,
            }),
        });
        events.retain(|it| *it != StartEvent::PreferencesChanged);
        let events = without_the_forges(events);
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
fn a_project_that_was_still_searched_is_asked_for_again_once_it_has_branches() {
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
    let named = |searched: &[&str]| {
        let mut places = fixtures::places();
        let mut projects = places.projects.iter_mut();
        let platform = projects.find(|it| it.name == project("platform")).unwrap();
        // Only a repository that was named is known before the search, and it has no `release/0.19`.
        platform.default_repositories = match searched {
            [] => Vec::new(),
            _ => vec!["example.com/acme/dashboards".parse().unwrap()],
        };
        let FoldersAre::Said { searched: is, .. } = &mut places.folders else {
            panic!("the fixtures say the folders");
        };
        *is = searched.iter().map(|it| project(it)).collect();
        places
    };
    let nothing = start.handle(StartInput::Places {
        question: *places,
        answer: Ok(named(&["platform"])),
    });
    assert_eq!(nothing, [], "the search goes on");

    let answered = start.handle(StartInput::Branches {
        question: *question,
        answer: Ok(fixtures::branches(list)),
    });
    let [StartEvent::PlacesAsked { question, .. }] = answered.as_slice() else {
        panic!("the projects are asked for again: {answered:?}");
    };
    let nothing = start.handle(StartInput::Places {
        question: *question,
        answer: Ok(named(&[])),
    });
    assert_eq!(nothing, []);
    let base = BaseView::Chosen("release/0.19".to_owned());
    assert_eq!(form(&start).base, base);
}

/// The projects of the fixtures, with these `folders` in `platform`, whose directory is still searched.
fn searched_with(folders: &[&str]) -> Places {
    let folders = folders.iter().map(|it| vec![folder(it)]).collect();
    Places {
        folders: FoldersAre::Said {
            folders: [(project("platform"), folders)].into(),
            searched: [project("platform")].into(),
        },
        ..fixtures::places()
    }
}

#[test]
fn the_folders_that_i_know_stay_when_the_daemon_says_the_projects_alone() {
    let mut window = Window::in_0_19();
    window
        .start
        .handle(StartInput::Command(StartCommand::Close));
    let opened = window.start.handle(StartInput::Open {
        project: Some(project("platform")),
        folders: vec![folder("0.19")],
    });
    let question = opened.iter().find_map(|it| match it {
        StartEvent::PlacesAsked { question, .. } => Some(*question),
        _ => None,
    });
    let mut without = fixtures::places();
    without.folders = FoldersAre::NotSaid;
    window.start.handle(StartInput::Places {
        question: question.expect("it asks for the projects"),
        answer: Ok(without),
    });

    window.look_for("");
    let menu = window.form().menu.as_ref().expect("the list is open");
    let folders = menu.lines.iter().map(|it| it.label.as_str());
    let folders: Vec<_> = folders.filter(|it| it.contains('/')).collect();
    assert_eq!(
        folders,
        ["platform/0.19", "platform/0.20", "platform/0.20/fixes"]
    );
}

#[test]
fn a_folder_is_not_offered_as_new_while_nobody_said_which_there_are() {
    let mut start = StartState::default();
    let opened = start.handle(StartInput::Open {
        project: Some(project("platform")),
        folders: Vec::new(),
    });
    let question = opened.iter().find_map(|it| match it {
        StartEvent::PlacesAsked { question, .. } => Some(*question),
        _ => None,
    });
    let mut places = fixtures::places();
    places.folders = FoldersAre::NotSaid;
    start.handle(StartInput::Places {
        question: question.expect("it asks for the projects"),
        answer: Ok(places),
    });
    let of = MenuOf::Project;
    start.handle(StartInput::Command(StartCommand::ToggleMenu { of }));
    let query = "0.19".to_owned();
    start.handle(StartInput::Command(StartCommand::Search { query }));

    let menu = form(&start).menu.as_ref().expect("the list is open");
    let lines: Vec<_> = menu.lines.iter().map(|it| it.label.as_str()).collect();
    assert_eq!(lines, [""; 0]);
    assert_eq!(
        menu.note.as_deref(),
        Some("It is not known which folders there are.")
    );
}

/// How long the dialog waits before it asks for the projects again, and the question it asks then.
fn asks_the_places_again(events: &[StartEvent]) -> (Question, u64) {
    match events {
        [StartEvent::PlacesAsked { question, after }] => (*question, after.as_secs()),
        other => panic!("the projects alone are asked for again: {other:?}"),
    }
}

/// A dialog at `platform`, which is still searched and has these `folders` so far, with the question for more.
fn while_it_is_searched(folders: &[&str]) -> (StartState, Question, u64) {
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
        StartEvent::BranchesAsked { question, list, .. },
    ] = opened.as_slice()
    else {
        panic!("it asks for the projects and the branches: {opened:?}");
    };
    start.handle(StartInput::Places {
        question: *places,
        answer: Ok(searched_with(folders)),
    });
    let answered = start.handle(StartInput::Branches {
        question: *question,
        answer: Ok(fixtures::branches(list)),
    });
    let (question, after) = asks_the_places_again(&answered);
    (start, question, after)
}

#[test]
fn a_project_that_is_searched_for_long_is_asked_for_ever_later() {
    let (mut start, mut question, after) = while_it_is_searched(&["0.19"]);
    let mut waited = vec![after];
    for _ in 0..7 {
        let answer = Ok(searched_with(&["0.19"]));
        let events = start.handle(StartInput::Places { question, answer });
        let after;
        (question, after) = asks_the_places_again(&events);
        waited.push(after);
    }
    assert_eq!(waited, [1, 2, 4, 8, 16, 32, 60, 60]);
}

/// The line of the open list that the keys are at.
fn line_i_am_at(start: &StartState) -> Option<&str> {
    let menu = form(start).menu.as_ref().expect("a list is open");
    let mut lines = menu.lines.iter();
    lines.find(|it| it.is_at).map(|it| it.label.as_str())
}

/// Opens the list of the projects, and goes to `platform/0.20` with the keys, or by what I type there.
fn at_0_20(start: &mut StartState, by: &StartCommand) {
    let of = MenuOf::Project;
    start.handle(StartInput::Command(StartCommand::ToggleMenu { of }));
    start.handle(StartInput::Command(by.clone()));
    assert_eq!(line_i_am_at(start), Some("platform/0.20"));
}

#[test]
fn enter_takes_the_folder_that_i_look_at_when_others_arrive_above_it() {
    let typed = StartCommand::Search {
        query: "0.".to_owned(),
    };
    for by in [StartCommand::Next, typed] {
        let (mut start, question, _) = while_it_is_searched(&["0.20"]);
        at_0_20(&mut start, &by);

        start.handle(StartInput::Places {
            question,
            answer: Ok(searched_with(&["0.18", "0.19", "0.20"])),
        });

        assert_eq!(line_i_am_at(&start), Some("platform/0.20"), "{by:?}");
        start.handle(StartInput::Command(StartCommand::Enter));
        assert_eq!(form(&start).project, "platform/0.20", "{by:?}");
    }
}

#[test]
fn enter_takes_nothing_when_the_folder_that_i_look_at_is_gone_and_the_keys_begin_at_the_top() {
    let (mut start, question, _) = while_it_is_searched(&["0.20"]);
    at_0_20(&mut start, &StartCommand::Next);

    start.handle(StartInput::Places {
        question,
        answer: Ok(searched_with(&["0.18", "0.19"])),
    });

    assert_eq!(line_i_am_at(&start), None);
    start.handle(StartInput::Command(StartCommand::Enter));
    assert!(form(&start).menu.is_some(), "the list stays open");
    assert_eq!(form(&start).project, "platform");
    start.handle(StartInput::Command(StartCommand::Next));
    assert_eq!(line_i_am_at(&start), Some("gadgets"));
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
            ..Places::default()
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
            ..Places::default()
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
    window.choose_session(FirstSession::Shell);
    window.type_a_command("npm run dev\nrm notes");
    window.said();
    window.press("cmd-enter");
    assert_eq!(window.said(), [], "it is more than one line");
    let problem = window.form().problem.as_deref();
    assert!(problem.is_some_and(|it| it.contains("one line")));
    let BesideView::Command(command) = &window.sessions().beside else {
        panic!("a shell is chosen");
    };
    assert!(command.has_the_keys, "I am where I can change it");

    window.type_a_command(" npm run dev ");
    assert_eq!(window.form().problem, None);
    assert_eq!(window.form().session.hint, "runs npm run dev");
    window.press("cmd-enter");
    let said = window.said();
    assert_eq!(said.first(), Some(&StartEvent::PreferencesChanged));
    let runs = Runs::Command {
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
    window.choose_session(FirstSession::None);
    window.type_in(Field::StartFrom, "signup");
    let (.., session) = window.create();
    assert_eq!(session, None);
    window.press("escape");
    let preferences = window.start.preferences();
    assert_eq!(preferences.session, FirstSession::None);
    assert_eq!(preferences.command, "npm run dev", "it is the last one");

    window.open(Some("gadgets"), &[]);
    window.choose_session(FirstSession::Shell);
    window.type_a_command(" ");
    window.type_in(Field::StartFrom, "signin");
    let (.., session) = window.create();
    assert_eq!(session, Some(Runs::Shell));
    assert_eq!(window.start.preferences().command, "");
}

#[test]
fn claude_is_told_what_the_workspace_starts_from_unless_that_is_only_a_name() {
    let mut window = Window::in_0_19();
    window.type_in(Field::StartFrom, "widgets#34");
    let hint = &window.form().session.hint;
    assert_eq!(hint, "gets the pull request");
    window.press("tab");
    window.press("enter");
    assert_eq!(window.settings()[3], "[Text of the pull request]");
    window.press("escape");
    let message = window.create_with_an_agent().message;
    let message = message.expect("it starts on something");
    let named = format!("{NAMED}\n\nThe text of this pull request follows.");
    assert!(message.as_str().starts_with(&named), "{}", message.as_str());
    assert!(message.as_str().ends_with("\n\nIt fails after a minute."));

    let mut window = Window::in_0_19();
    window.type_in(Field::StartFrom, " Partition metrics ");
    assert_eq!(window.form().session.hint, "gets your words");
    let words = claude(None, Some("Partition metrics"));
    assert_eq!(window.create_with_an_agent(), words);

    let mut window = Window::in_0_19();
    window.type_in(Field::StartFrom, "login");
    assert_eq!(window.form().session.hint, "");
    assert_eq!(window.create_with_an_agent(), claude(None, None));
}

/// What Claude is told of the pull request `widgets#34` when its text cannot be read.
const NAMED: &str = "example.com/acme/widgets#34: fix(client): retry after a timeout";

/// The dialog that waits for the text of `widgets#34`, for Claude to start on it.
fn reading() -> (Window, Question) {
    let mut window = Window::in_0_19();
    window.type_in(Field::StartFrom, "widgets#34");
    window.said();
    // Not through the window, which answers at once.
    let mut events = create(&mut window.start);
    events.retain(|it| *it != StartEvent::PreferencesChanged);
    let [StartEvent::ItemTextAsked { question, read }] = events.as_slice() else {
        panic!("the text is read before anything is made: {events:?}");
    };
    assert_eq!(read.repository.to_string(), "example.com/acme/widgets");
    assert_eq!(read.number.get(), 34);
    let question = *question;
    (window, question)
}

fn no_text(question: Question) -> StartInput {
    let answer = Err("its forge is switched off".to_owned());
    StartInput::ItemText { question, answer }
}

#[test]
fn the_dialog_says_that_it_reads_and_a_second_create_makes_no_other() {
    let (mut window, question) = reading();
    let button = ButtonView::Running("Reading the pull request…");
    assert_eq!(window.form().button, button);
    assert_eq!(create(&mut window.start), []);

    let answer = Ok(ItemText::new("It fails."));
    let events = window
        .start
        .handle(StartInput::ItemText { question, answer });
    let [StartEvent::WorkspaceAsked { question: made, .. }] = events.as_slice() else {
        panic!("one workspace is asked for: {events:?}");
    };
    assert_eq!(window.form().button, ButtonView::Running("Creating…"));
    assert_eq!(create(&mut window.start), []);
    assert_eq!(window.start.handle(no_text(question)), [], "it is read");
    let workspace = address("platform/retry");
    let session = Some(SessionId::from("a1b2c3d4"));
    window.end(*made, Outcome::Made { workspace, session });
    let said = window.said();
    assert!(!said.iter().any(|it| matches!(it, StartEvent::Say(_))));
}

#[test]
fn without_the_text_claude_starts_with_the_title_and_i_am_told_why_once_it_did() {
    enum Then {
        Waits,
        ClosesTheDialog,
        StartsTheSessionAgain,
    }
    for then in [
        Then::Waits,
        Then::ClosesTheDialog,
        Then::StartsTheSessionAgain,
    ] {
        let (mut window, question) = reading();
        if matches!(then, Then::ClosesTheDialog) {
            window.press("escape");
            assert_eq!(window.said(), [StartEvent::Closed]);
        }
        window.take(no_text(question));
        let said = window.said();
        let [StartEvent::WorkspaceAsked { start, session, .. }] = said.as_slice() else {
            panic!("the workspace is made all the same: {said:?}");
        };
        let agent = claude(None, Some(NAMED));
        assert_eq!(*session, Some(Runs::Agent { agent }));

        let mut question = question;
        if matches!(then, Then::StartsTheSessionAgain) {
            let outcome = Creating::SessionNotStarted.outcome(start, session.as_ref());
            window.end(question, outcome.expect("it is answered"));
            assert_eq!(window.said(), [], "nothing started yet");
            window.press("cmd-enter");
            let said = window.said();
            let [
                StartEvent::SessionAsked {
                    question: again, ..
                },
            ] = said.as_slice()
            else {
                panic!("its session is asked for: {said:?}");
            };
            question = *again;
        }
        let workspace = address("platform/retry");
        let session = Some(SessionId::from("a1b2c3d4"));
        window.end(question, Outcome::Made { workspace, session });
        let said = window.said();
        let Some(StartEvent::Say(toast)) = said.last() else {
            panic!("a toast says it: {said:?}");
        };
        assert_eq!(toast.title, "Claude started without the text of widgets#34");
        assert_eq!(
            toast.reason,
            "Its forge is switched off. It was told the number and the title alone."
        );
    }
}

#[test]
fn when_it_is_not_known_whether_claude_started_i_am_still_told_that_it_has_no_text() {
    for closes_the_dialog in [true, false] {
        let (mut window, question) = reading();
        if closes_the_dialog {
            window.press("escape");
        }
        window.take(no_text(question));
        window.said();
        let outcome = Outcome::SessionNotAnswered {
            workspace: address("platform/retry"),
            reason: "the daemon gave no answer".to_owned(),
        };
        window.end(question, outcome);

        let said = window.said();
        let reason = match said.as_slice() {
            [StartEvent::Say(toast)] => &toast.reason,
            _ => {
                &window
                    .form()
                    .half_way
                    .as_ref()
                    .expect("what is there")
                    .reason
            }
        };
        let expected = "The daemon gave no answer. If Claude started, it did so without the text of \
                        widgets#34. Its forge is switched off.";
        assert!(reason.starts_with(expected), "{reason}");
    }
}

#[test]
fn without_any_answer_i_am_still_told_that_claude_may_have_started_without_the_text() {
    for closes_the_dialog in [true, false] {
        let (mut window, question) = reading();
        if closes_the_dialog {
            window.press("escape");
        }
        window.take(no_text(question));
        window.said();
        let reason = "the daemon gave no answer".to_owned();
        window.end(question, Outcome::NotAnswered { reason });

        let said = window.said();
        let told = match said.as_slice() {
            [StartEvent::Say(toast)] => format!("{}: {}", toast.title, toast.reason),
            _ => window.form().problem.clone().expect("what is not known"),
        };
        assert!(told.contains("not known"), "{told}");
        assert!(told.contains("The daemon gave no answer."), "{told}");
        let expected = "If Claude started, it did so without the text of widgets#34. Its forge is";
        assert!(told.contains(expected), "{told}");
    }
}

#[test]
fn of_a_text_that_is_too_long_claude_gets_the_beginning_and_i_am_told() {
    let (mut window, question) = reading();
    let answer = Ok(ItemText::new("é".repeat(FirstMessage::LONGEST)));
    window.take(StartInput::ItemText { question, answer });
    let said = window.said();
    assert!(!format!("{said:?}").contains('é'), "no log gets it");
    let workspace = address("platform/retry");
    let session = Some(SessionId::from("a1b2c3d4"));
    window.end(question, Outcome::Made { workspace, session });
    let said = window.said();
    let Some(StartEvent::Say(toast)) = said.last() else {
        panic!("a toast says it: {said:?}");
    };
    assert_eq!(
        toast.title,
        "Claude started without the whole text of widgets#34"
    );
}

#[test]
fn no_text_is_read_for_a_shell_or_for_claude_that_is_told_nothing() {
    for is_told_nothing in [true, false] {
        let mut window = Window::in_0_19();
        window.type_in(Field::StartFrom, "widgets#34");
        if is_told_nothing {
            window.run(StartCommand::Set(Setting::Told(Told::Nothing)));
        } else {
            window.choose_session(FirstSession::Shell);
        }
        let events = create(&mut window.start);
        let reads = |it: &StartEvent| matches!(it, StartEvent::ItemTextAsked { .. });
        assert!(!events.iter().any(reads), "{events:?}");
    }
}

#[test]
fn how_claude_starts_is_chosen_with_the_keys_and_kept_for_the_next_dialog() {
    let mut window = Window::in_0_19();
    window.type_in(Field::StartFrom, "Partition metrics");
    assert_eq!(window.start.command_for("right"), None, "the field has it");
    window.press("tab");
    window.press("enter");
    let names = window.sessions().sessions.iter();
    let names: Vec<&str> = names.map(|(_, it)| it.label.as_str()).collect();
    assert_eq!(names, ["Claude", "Plain shell", "No session"]);

    window.press("right");
    window.press("down");
    window.press("enter");
    let of_the_model = ["Its default", "> [Largest]", "Fastest"];
    let of_the_message = ["[What it starts from]", "Nothing"];
    assert_eq!(
        window.settings(),
        [&of_the_model[..], &of_the_message[..]].concat()
    );
    window.press("up");
    window.press("up");
    window.press("enter");
    assert_eq!(
        window.settings()[3..],
        ["What it starts from", "> [Nothing]"]
    );
    window.press("left");
    window.press("enter");
    assert_eq!(window.form().sessions, None);
    assert_eq!(window.form().field, Field::Session);
    assert_eq!(window.form().session.hint, "largest model");

    let agent = window.create_with_an_agent();
    assert_eq!(agent, claude(Some("opus"), None));
    window.press("escape");

    window.open(Some("gadgets"), &[]);
    window.type_in(Field::StartFrom, "Log me out");
    window.run(StartCommand::Set(Setting::Model(Model::Fastest)));
    let agent = window.create_with_an_agent();
    assert_eq!(agent, claude(Some("haiku"), None), "nothing is told again");
}

#[test]
fn up_and_down_choose_who_starts_and_the_command_keeps_the_keys_that_move_in_it() {
    let mut window = Window::in_0_19();
    window.press("tab");
    window.press("enter");
    window.press("up");
    assert_eq!(window.form().session.label, "No session", "it goes round");
    window.press("right");
    let beside = BesideView::Nothing("Only the workspace is made.");
    assert_eq!(window.sessions().beside, beside);

    window.press("up");
    window.press("right");
    assert_eq!(window.start.command_for("left"), None, "it moves the caret");
    window.press("down");
    assert_eq!(window.form().session.label, "No session");
    window.press("escape");
    assert_eq!(window.form().sessions, None);
    assert!(window.start.view().is_some(), "only the list is closed");
}

#[test]
fn a_workspace_whose_agent_did_not_start_says_why_and_how_i_start_it_there() {
    let mut window = Window::in_0_19();
    window.type_in(Field::StartFrom, "login");
    let (question, start, session) = window.create();
    let outcome = Creating::AgentNotStarted.outcome(&start, session.as_ref());
    window.end(question, outcome.expect("it is answered"));
    let half_way = window.form().half_way.as_ref().expect("what is there");
    assert_eq!(
        half_way.title,
        "platform/0.19/login is made, and Claude did not start"
    );
    assert!(half_way.reason.contains("is not on the PATH"));
    assert_eq!(
        half_way.go_on,
        "Start it with `komrade agent claude \"<what it is to do>\"` in its terminal."
    );
    assert_eq!(half_way.second_button, None, "it has its session");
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
fn what_may_be_made_is_asked_for_again_by_the_same_name_and_not_by_a_new_one() {
    let mut window = Window::in_0_19();
    window.type_in(Field::StartFrom, "Partition metrics");
    let (question, first, _) = window.create();

    // Not through the window, which answers at once.
    let reason = "the daemon gave no answer".to_owned();
    let outcome = Outcome::NotAnswered { reason };
    let events = window.start.handle(StartInput::Ended { question, outcome });

    let proposes = |it: &StartEvent| matches!(it, StartEvent::ProposalsAsked { .. });
    assert!(!events.iter().any(proposes), "{events:?}");
    let problem = window.form().problem.clone().expect("what is not known");
    assert!(problem.contains("not known"), "{problem}");
    let (_, second, _) = window.create();
    assert_eq!(second, first, "the daemon refuses a name that is taken");
}

#[test]
fn what_may_be_made_of_an_item_is_not_looked_up_again_on_a_forge_that_did_not_answer_yet() {
    let mut start = without_proposals();
    let at_once = typed(&mut start, "after a");
    answer_from_the_fixtures(&mut start, &at_once);
    start.handle(StartInput::Command(StartCommand::Next));
    let events = create(&mut start);
    let question = events.iter().find_map(|it| match it {
        StartEvent::ItemTextAsked { question, .. } => Some(*question),
        _ => None,
    });
    let question = question.expect("its text is read first");

    let reason = "the daemon gave no answer".to_owned();
    let outcome = Outcome::NotAnswered { reason };
    let events = start.handle(StartInput::Ended { question, outcome });

    // The same item may come back with a workspace of another name.
    assert_eq!(events, []);
    assert_eq!(form(&start).button, ButtonView::On("Create"));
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
    window.choose_session(FirstSession::Shell);
    window.type_a_command("npm run dev");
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
    assert_eq!(*runs, Runs::Command { command });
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
    .chain([
        (
            Outcome::CommandNotStarted {
                workspace: workspace(),
                session: session(),
                reason: reason(),
            },
            Some(session()),
        ),
        (
            Outcome::CommandNotKnown {
                workspace: workspace(),
                session: session(),
                reason: reason(),
            },
            Some(session()),
        ),
        (
            Outcome::AgentNotStarted {
                workspace: workspace(),
                session: session(),
                reason: reason(),
            },
            Some(session()),
        ),
    ]) {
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
fn a_command_that_may_run_is_looked_for_before_i_type_it() {
    let (mut window, question) = making("login");

    window.end(
        question,
        Outcome::CommandNotKnown {
            workspace: address("platform/0.19/login"),
            session: SessionId::from("a1b2c3d4"),
            reason: "tmux did not answer".to_owned(),
        },
    );

    let half_way = window
        .form()
        .half_way
        .clone()
        .expect("it says what is there");
    assert!(
        half_way
            .title
            .contains("not known whether its command started"),
        "{half_way:?}"
    );
    assert!(
        half_way
            .go_on
            .contains("look whether the command ran before you type"),
        "{half_way:?}"
    );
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
