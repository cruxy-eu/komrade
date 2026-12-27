//! The dialog as the window drives it: what I do, what it asks of the daemon, and what comes back.

use komrade_hq_start::fixtures::{self, Creating};
use komrade_hq_start::{
    BaseView, ButtonView, Field, FirstSession, FormView, MenuOf, Outcome, Places, Question,
    StartCommand, StartEvent, StartInput, StartState, StartView, repeats,
};
use komrade_kernel::{BranchName, FactoryName, FolderName, WorkspaceAddress};
use komrade_workspaces_api::{ProposeWorkspace, StartOn, StartWorkspace};

fn factory(name: &str) -> FactoryName {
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
    /// A window whose dialog is open, in the folder `0.19` of the factory `platform`.
    fn in_0_19() -> Self {
        let mut window = Self::default();
        window.open(Some("platform"), &["0.19"]);
        window
    }

    fn open(&mut self, at: Option<&str>, folders: &[&str]) {
        self.take(StartInput::Open {
            factory: at.map(factory),
            folders: folders.iter().map(|it| folder(it)).collect(),
        });
    }

    /// Hands the dialog `input`, and answers what it asks until it asks for nothing that only reads.
    fn take(&mut self, input: StartInput) {
        let mut inputs = vec![input];
        while let Some(input) = inputs.pop() {
            for event in self.start.handle(input) {
                match event {
                    StartEvent::PlacesAsked { question } => inputs.push(StartInput::Places {
                        question,
                        answer: Ok(fixtures::places()),
                    }),
                    StartEvent::BranchesAsked { question, list } => {
                        inputs.push(StartInput::Branches {
                            question,
                            answer: Ok(fixtures::branches(&list)),
                        });
                    }
                    StartEvent::ProposalsAsked { question, propose } => {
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
    fn create(&mut self) -> (Question, StartWorkspace, FirstSession) {
        self.said();
        self.run(StartCommand::Create);
        match self.said().as_slice() {
            [
                StartEvent::WorkspaceAsked {
                    question,
                    start,
                    session,
                },
            ] => (*question, start.as_ref().clone(), *session),
            other => panic!("one workspace is asked for, and not {other:?}"),
        }
    }

    fn end(&mut self, question: Question, outcome: Outcome) {
        self.take(StartInput::Ended { question, outcome });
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
    assert_eq!(form.factory, "platform");
    assert_eq!(form.folder.as_deref(), Some("0.19"));
    assert_eq!(form.base, BaseView::Chosen("release/0.19".to_owned()));
    assert_eq!(form.field, Field::StartFrom);
    assert_eq!(form.makes, None);
    assert_eq!(form.button, ButtonView::Off("Create"));

    window.type_in(Field::StartFrom, "Partition metrics");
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
    assert_eq!(start.factory, factory("platform"));
    assert_eq!(start.folders, [folder("0.19")]);
    assert_eq!(start.prompt, "Partition metrics");
    assert_eq!(start.name, Some("partition-metrics".parse().unwrap()));
    assert_eq!(
        start.branch,
        Some(StartOn::New(branch("partition-metrics")))
    );
    assert_eq!(start.base, Some(branch("release/0.19")));
    assert_eq!(session, FirstSession::Shell);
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
                workspace: address("platform/0.19/scratch")
            }
        ]
    );
    assert_eq!(window.start.view(), None);
}

#[test]
fn a_number_is_refused_with_what_the_input_takes() {
    let mut window = Window::in_0_19();
    window.type_in(Field::StartFrom, "#123");
    let results = &window.form().results;
    assert_eq!(results.lines, []);
    let note = results.note.as_deref().expect("why there is nothing");
    assert!(note.starts_with("Numbers and links"), "{note}");
    assert_eq!(window.form().problem, None, "it is said once");
    window.said();
    window.press("cmd-enter");
    assert_eq!(window.said(), []);
}

/// Opens the dialog with every answer but the proposals, and returns it.
fn without_proposals() -> StartState {
    let mut start = StartState::default();
    let mut inputs = vec![StartInput::Open {
        factory: Some(factory("platform")),
        folders: Vec::new(),
    }];
    while let Some(input) = inputs.pop() {
        for event in start.handle(input) {
            match event {
                StartEvent::PlacesAsked { question } => inputs.push(StartInput::Places {
                    question,
                    answer: Ok(fixtures::places()),
                }),
                StartEvent::BranchesAsked { question, list } => inputs.push(StartInput::Branches {
                    question,
                    answer: Ok(fixtures::branches(&list)),
                }),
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

fn asked(events: &[StartEvent]) -> (Question, ProposeWorkspace) {
    match events {
        [StartEvent::ProposalsAsked { question, propose }] => (*question, propose.clone()),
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
    let create = StartInput::Command(StartCommand::Create);
    assert_eq!(start.handle(create), []);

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
fn without_a_factory_it_says_what_one_is_and_how_i_make_one() {
    let mut start = StartState::default();
    let opened = start.handle(StartInput::Open {
        factory: None,
        folders: Vec::new(),
    });
    let [StartEvent::Opened, StartEvent::PlacesAsked { question }] = opened.as_slice() else {
        panic!("it opens and asks for the factories: {opened:?}");
    };
    assert_eq!(start.view(), Some(&StartView::Reading));
    let nothing = start.handle(StartInput::Places {
        question: *question,
        answer: Ok(Places::default()),
    });
    assert_eq!(nothing, []);
    let Some(StartView::NoFactory(says)) = start.view() else {
        panic!("it says that there is no factory: {:?}", start.view());
    };
    let command = says.command;
    assert!(command.starts_with("komrade factory add "), "{command}");
    let copy = StartInput::Command(StartCommand::CopyCommand);
    let text = command.to_owned();
    assert_eq!(start.handle(copy), [StartEvent::Copied { text }]);
    let create = StartInput::Command(StartCommand::Create);
    assert_eq!(start.handle(create), []);
}

#[test]
fn a_daemon_that_does_not_answer_is_no_missing_factory() {
    let mut start = StartState::default();
    let opened = start.handle(StartInput::Open {
        factory: None,
        folders: Vec::new(),
    });
    let Some(StartEvent::PlacesAsked { question }) = opened.last() else {
        panic!("it asks for the factories: {opened:?}");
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
fn at_a_factory_that_is_gone_it_opens_at_the_first_one() {
    let mut window = Window::default();
    window.open(Some("sprockets"), &["0.19"]);
    assert_eq!(window.form().factory, "gadgets");
    assert_eq!(window.form().folder, None);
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

    window.run(StartCommand::ToggleMenu { of: MenuOf::Folder });
    assert_eq!(window.lines(), ["No folder", "0.19", "0.20", "0.20/fixes"]);
    window.run(StartCommand::ChooseLine { at: 2 });
    let form = window.form();
    assert_eq!(form.folder.as_deref(), Some("0.20"));
    assert_eq!(form.base, BaseView::Chosen("default branch".to_owned()));
    assert_eq!(form.input, "login");
    let makes = form.makes.as_ref().expect("a workspace to make");
    assert_eq!(makes.workspace, "platform/0.20/login");
}

#[test]
fn a_folder_that_is_not_there_is_made_by_typing_its_name() {
    let mut window = Window::in_0_19();
    window.run(StartCommand::ToggleMenu { of: MenuOf::Folder });
    window.run(StartCommand::Search {
        query: "0.21".to_owned(),
    });
    assert_eq!(window.lines(), ["0.21"]);
    window.press("enter");
    assert_eq!(window.form().folder.as_deref(), Some("0.21"));
    assert_eq!(window.form().field, Field::StartFrom);
}

#[test]
fn a_factory_is_found_by_its_repository_and_one_repository_can_be_chosen() {
    let mut window = Window::default();
    window.open(Some("gadgets"), &[]);
    window.type_in(Field::StartFrom, "login");
    window.run(StartCommand::ToggleMenu {
        of: MenuOf::Factory,
    });
    window.run(StartCommand::Search {
        query: "widg".to_owned(),
    });
    assert_eq!(window.lines(), ["widgets"]);
    window.press("enter");
    let form = window.form();
    assert_eq!(form.factory, "platform");
    assert_eq!(form.repository.as_deref(), Some("widgets"));
    let (_, start, _) = window.create();
    let repositories: Vec<&str> = start.repositories.iter().map(|it| it.name()).collect();
    assert_eq!(repositories, ["widgets"]);
}

#[test]
fn the_first_session_that_i_choose_is_the_one_that_the_next_dialog_starts_with() {
    let mut window = Window::in_0_19();
    window.said();
    window.run(StartCommand::ToggleMenu {
        of: MenuOf::Session,
    });
    window.press("down");
    window.press("enter");
    assert_eq!(
        window.said(),
        [StartEvent::SessionPreferred(FirstSession::None)]
    );
    assert_eq!(window.start.preferred(), FirstSession::None);
    window.press("escape");

    window.open(Some("gadgets"), &[]);
    window.type_in(Field::StartFrom, "login");
    let (.., session) = window.create();
    assert_eq!(session, FirstSession::None);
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
        },
    );
    assert_eq!(
        window.said(),
        [
            StartEvent::Closed,
            StartEvent::WorkspaceChosen { workspace }
        ]
    );
}

#[test]
fn a_session_that_did_not_start_is_started_again_and_the_workspace_is_not_made_twice() {
    let mut window = Window::in_0_19();
    window.type_in(Field::StartFrom, "login");
    let (question, start, session) = window.create();
    let outcome = Creating::SessionNotStarted.outcome(&start, session);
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
        },
    ] = said.as_slice()
    else {
        panic!("only its session is asked for: {said:?}");
    };
    assert_eq!(*workspace, address("platform/0.19/login"));
    assert_eq!(directory.to_str(), Some("/work/platform/0.19/login"));

    let made = Outcome::Made {
        workspace: workspace.clone(),
    };
    window.end(*question, made);
    assert_eq!(window.start.view(), None);
}

#[test]
fn after_any_other_failure_half_way_the_button_goes_to_the_workspace() {
    let workspace = || address("platform/0.19/login");
    let reason = || "the disk is full".to_owned();
    for outcome in [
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
        Outcome::SessionNotShown {
            workspace: workspace(),
            reason: reason(),
        },
    ] {
        let (mut window, question) = making("login");
        window.end(question, outcome.clone());
        assert_eq!(window.form().button, ButtonView::On("Open workspace"));
        window.press("cmd-enter");
        assert_eq!(
            window.said(),
            [
                StartEvent::Closed,
                StartEvent::WorkspaceChosen {
                    workspace: workspace()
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
    window.end(question, Outcome::Made { workspace });
    assert_eq!(window.said(), []);
}

#[test]
fn tab_goes_round_the_fields_and_escape_closes_the_list_before_the_dialog() {
    let mut window = Window::in_0_19();
    let mut fields = Vec::new();
    for _ in 0..6 {
        window.press("tab");
        fields.push(window.form().field);
    }
    assert_eq!(
        fields,
        [
            Field::Session,
            Field::Advanced,
            Field::Factory,
            Field::Folder,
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
