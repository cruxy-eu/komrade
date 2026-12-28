//! The list of who starts first: the sessions at its left, and at its right what the one that I am at starts with.

use komrade_agents::{AgentCli, TextTold, first_message, with_text};
use komrade_kernel::ItemReference;
use komrade_review_api::ItemText;
use komrade_sessions_api::{
    AgentCli as AgentOnTheWire, AgentToStart, CommandLine, CommandLineError, FirstMessage,
    FirstMessageError, ModelName,
};
use komrade_workspaces_api::{ForgeItem, ItemKind};

use crate::preferences::{FirstSession, SessionRuns, Setting, Told};
use crate::state::Form;
use crate::view::{BesideView, CommandView, MenuLine, SessionsView, Symbol};
use crate::words;

/// Where the keys are in the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InSessions {
    /// At the session that is chosen.
    Sessions,
    /// At this one of the settings of the agent.
    Settings { at: usize },
    /// In the command that a plain shell runs first.
    Command,
}

/// What a workspace starts from, as an agent can be told it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StartsFrom<'a> {
    Item(&'a ForgeItem),
    /// My words, which say what to do.
    Words,
    /// A name or a branch, which says nothing to do.
    Name,
    /// Nothing that is known: nothing is typed, or a number or a link that nobody found yet.
    Nothing,
}

impl<'a> StartsFrom<'a> {
    pub(crate) fn of(input: &str, item: Option<&'a ForgeItem>) -> Self {
        let input = input.trim();
        match item {
            Some(item) => Self::Item(item),
            None if input.is_empty() => Self::Nothing,
            None if input.parse::<ItemReference>().is_ok() => Self::Nothing,
            None if first_message(input, None).is_some() => Self::Words,
            None => Self::Name,
        }
    }
}

/// Why the first session cannot start with what is filled in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Unfit {
    Command(CommandLineError),
    Message(FirstMessageError),
}

/// What the first session of `form` runs, or none when nobody starts.
pub(crate) fn runs(form: &Form, item: Option<&ForgeItem>) -> Result<Option<SessionRuns>, Unfit> {
    Ok(match form.session {
        FirstSession::Claude => {
            let told = match form.told {
                Told::WhatItStartsFrom => message(&form.input, item),
                Told::Nothing => None,
            };
            let message = told.map(FirstMessage::new).transpose();
            let model = form.model.size().map(|size| AgentCli::Claude.model(size));
            Some(SessionRuns::Agent {
                agent: AgentToStart {
                    cli: AgentOnTheWire::Claude,
                    model: model.and_then(|it| ModelName::new(it).ok()),
                    message: message.map_err(Unfit::Message)?,
                },
            })
        }
        FirstSession::Shell if form.command.trim().is_empty() => Some(SessionRuns::Shell),
        FirstSession::Shell => Some(SessionRuns::Command {
            command: CommandLine::new(&form.command).map_err(Unfit::Command)?,
        }),
        FirstSession::None => None,
    })
}

/// The same message as `komrade workspace start --agent` hands over.
fn message(input: &str, item: Option<&ForgeItem>) -> Option<String> {
    let item = item.map(|item| komrade_agents::ForgeItem {
        repository: item.repository.to_string(),
        number: item.number.get(),
        title: item.title.clone(),
    });
    first_message(input, item)
}

/// `message`, which names `item`, with the text of that.
pub(crate) fn told(
    message: &FirstMessage,
    item: &ForgeItem,
    text: &ItemText,
) -> Result<(FirstMessage, TextTold), FirstMessageError> {
    let text = komrade_agents::ItemText {
        kind: match item.kind {
            ItemKind::Issue { .. } => komrade_agents::ItemKind::Issue,
            ItemKind::PullRequest { .. } => komrade_agents::ItemKind::PullRequest,
        },
        host: item.repository.host(),
        text: text.as_str(),
    };
    let named = message.as_str().to_owned();
    let (message, how_much) = with_text(named, text, FirstMessage::LONGEST);
    Ok((FirstMessage::new(message)?, how_much))
}

/// The line that says who starts, while the list is closed.
pub(crate) fn chosen(form: &Form, from: StartsFrom<'_>) -> MenuLine {
    let command = form.command.trim();
    let hint = match form.session {
        FirstSession::Claude => {
            let gets = match form.told {
                Told::WhatItStartsFrom => words::gets(from),
                Told::Nothing => None,
            };
            let said = [words::with_model(form.model), gets];
            said.into_iter().flatten().collect::<Vec<_>>().join(", ")
        }
        FirstSession::Shell if !command.is_empty() => words::runs(command),
        FirstSession::Shell | FirstSession::None => String::new(),
    };
    MenuLine {
        hint,
        ..session_line(form.session)
    }
}

fn session_line(session: FirstSession) -> MenuLine {
    MenuLine {
        symbol: Some(match session {
            FirstSession::Claude => Symbol::Claude,
            FirstSession::Shell => Symbol::Shell,
            FirstSession::None => Symbol::Nothing,
        }),
        ..MenuLine::of(words::session(session).to_owned())
    }
}

/// What the window shows of the list, with the keys `at` a place in it.
pub(crate) fn view(at: InSessions, form: &Form, from: StartsFrom<'_>) -> SessionsView {
    let sessions = FirstSession::ALL.into_iter().map(|session| {
        let is_chosen = form.session == session;
        let line = MenuLine {
            is_chosen,
            is_at: is_chosen,
            ..session_line(session)
        };
        (session, line)
    });
    SessionsView {
        sessions: sessions.collect(),
        beside: match form.session {
            FirstSession::Claude => BesideView::Agent(settings(at, form, from)),
            FirstSession::Shell => BesideView::Command(CommandView {
                caption: words::RUNS_FIRST,
                command: form.command.clone(),
                takes: words::A_COMMAND,
                has_the_keys: at == InSessions::Command,
            }),
            FirstSession::None => BesideView::Nothing(words::ONLY_THE_WORKSPACE),
        },
    }
}

fn settings(at: InSessions, form: &Form, from: StartsFrom<'_>) -> Vec<(Setting, MenuLine)> {
    let mut above = None;
    let lines = Setting::all().enumerate().map(|(place, setting)| {
        let (caption, label, is_chosen) = match setting {
            Setting::Model(model) => (words::MODEL, words::model(model), form.model == model),
            Setting::Told(told) => (
                words::FIRST_MESSAGE,
                words::told(told, from),
                form.told == told,
            ),
        };
        let is_first = above.replace(caption) != Some(caption);
        let is_only_a_name =
            setting == Setting::Told(Told::WhatItStartsFrom) && from == StartsFrom::Name;
        let line = MenuLine {
            heading: is_first.then(|| caption.to_owned()),
            hint: match is_only_a_name {
                true => words::ONLY_A_NAME.to_owned(),
                false => String::new(),
            },
            is_chosen,
            is_at: at == InSessions::Settings { at: place },
            ..MenuLine::of(label.to_owned())
        };
        (setting, line)
    });
    lines.collect()
}
