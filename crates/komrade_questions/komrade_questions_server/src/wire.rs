//! The questions as the wire has them.

use komrade_kernel::{SessionAddress, SessionId};
use komrade_questions as core;
use komrade_questions_api as api;

pub(crate) fn list(questions: &core::Questions, now: core::Now) -> api::OpenQuestions {
    api::OpenQuestions {
        questions: questions.open().map(open_question).collect(),
        unreadable: questions.unreadable().cloned().collect(),
        in_terminals: in_terminals(&questions.stand_still().all),
        terminals: terminals(questions.stand_still().terminals),
        over: questions.just_over(now).map(over).collect(),
        keeping: keeping(questions.keeping()),
    }
}

pub(crate) fn keeping(keeping: &core::Keeping) -> api::Keeping {
    match keeping {
        core::Keeping::Kept => api::Keeping::Kept,
        core::Keeping::NotKept { reason } => api::Keeping::NotKept {
            reason: reason.clone(),
        },
    }
}

pub(crate) fn log_page(page: core::LogPage, keeping: api::Keeping) -> api::LogPage {
    let mut questions = Vec::new();
    let mut unreadable = Vec::new();
    for row in page.rows {
        match row {
            core::LogRow::Over(it) => questions.push(over(&it)),
            core::LogRow::Unreadable { id, reason } => {
                unreadable.push(api::UnreadableQuestion { id, reason });
            }
        }
    }
    api::LogPage {
        questions,
        unreadable,
        older: page.older,
        keeping,
    }
}

pub(crate) fn terminals(terminals: core::Terminals) -> api::Terminals {
    match terminals {
        core::Terminals::Known => api::Terminals::Known,
        core::Terminals::NotKnown => api::Terminals::NotKnown,
    }
}

pub(crate) fn in_terminals(all: &[core::InTerminal]) -> Vec<api::InTerminal> {
    let one = |it: &core::InTerminal| api::InTerminal {
        asker: api::Asker {
            session: it.session.clone(),
            address: it.address.clone(),
            helper: it.helper.clone(),
        },
        on: match it.on {
            core::StandsStillOn::Question => api::StandsStillOn::Question,
            core::StandsStillOn::Permission => api::StandsStillOn::Permission,
            core::StandsStillOn::Login => api::StandsStillOn::Login,
            core::StandsStillOn::NotSaid => api::StandsStillOn::NotSaid,
        },
        since: it.since,
    };
    all.iter().map(one).collect()
}

pub(crate) fn open_question(open: &core::OpenQuestion) -> api::OpenQuestion {
    api::OpenQuestion {
        question: question(&open.question),
        sent: open.sent.as_ref().map(sent),
        answered: match open.answered {
            core::AnsweredWhere::Here => api::AnsweredWhere::Here,
            core::AnsweredWhere::InItsTerminal => api::AnsweredWhere::InItsTerminal,
        },
    }
}

pub(crate) fn over(over: &core::Over) -> api::Over {
    api::Over {
        question: question(&over.question),
        sent: over.sent.as_ref().map(sent),
        how: how(&over.how),
        at: over.at,
    }
}

fn question_ref(of: &core::QuestionRef) -> api::QuestionRef {
    match of {
        core::QuestionRef::PullRequest { repository, number } => api::QuestionRef::PullRequest {
            repository: repository.clone(),
            number: *number,
        },
    }
}

fn question(question: &core::Question) -> api::Question {
    let core::Asked::Choice(parts) = &question.asked;
    api::Question {
        id: question.id.clone(),
        asker: api::Asker {
            session: question.asker.session.clone(),
            address: question.address.clone(),
            helper: question.asker.helper.clone(),
        },
        refs: question.refs.iter().map(question_ref).collect(),
        asked: api::Asked::Choice {
            parts: parts.iter().map(part).collect(),
        },
        asked_at: question.asked_at,
    }
}

fn part(part: &core::Part) -> api::Part {
    let text = |line: &core::Line| api::QuestionText::new(line.as_str());
    let choice = |it: &core::Choice| api::Choice {
        answer: text(it.answer()),
        leads_to: it.leads_to().map(text),
    };
    api::Part {
        text: text(part.text()),
        title: part.title().map(text),
        choices: part.choices().iter().map(choice).collect(),
        recommends: part.advice().map(|advice| match advice {
            core::Advice::Recommends { answer } => answer,
        }),
        pick: match part.pick() {
            core::Pick::One => api::Pick::One,
            core::Pick::Several => api::Pick::Several,
        },
        is_cut: !part.is_whole(),
    }
}

fn sent(sent: &core::Sent) -> api::Sent {
    api::Sent {
        given: given(&sent.given),
        at: sent.at,
    }
}

fn how(how: &core::How) -> api::How {
    match how {
        core::How::Answered => api::How::Answered,
        core::How::InItsTerminal { given: ended } => api::How::InItsTerminal {
            given: ended.as_ref().map(given),
        },
        core::How::WentOn => api::How::WentOn,
        core::How::NotKnown => api::How::NotKnown,
        core::How::AskerGone => api::How::AskerGone,
    }
}

fn given(given: &core::Given) -> Vec<api::PartGiven> {
    let words = |it: &core::OwnWords| api::QuestionText::new(it.as_str());
    let part = |it: &core::PartGiven| api::PartGiven {
        answers: it.answers.clone(),
        words: it.words.as_ref().map(words),
    };
    given.iter().map(part).collect()
}

/// What `session` asks, or why it is no question.
pub(crate) fn ask(
    session: SessionId,
    address: Option<SessionAddress>,
    ask: api::Ask,
) -> Result<core::Ask, String> {
    let parts = match ask.asked {
        api::Asked::Choice { parts } => core_parts(&parts)?,
        api::Asked::Unknown => return Err("this daemon does not know what it asks".to_owned()),
    };
    Ok(core::Ask {
        id: ask.id,
        asker: asker(session, ask.speaker),
        address,
        asked: core::Asked::Choice(parts),
        asked_at: ask.asked_at,
        answered: match ask.answered {
            api::AnsweredWhere::Here => core::AnsweredWhere::Here,
            api::AnsweredWhere::InItsTerminal => core::AnsweredWhere::InItsTerminal,
        },
    })
}

pub(crate) fn dialog_opened(
    session: SessionId,
    opened: api::DialogOpened,
) -> Result<core::DialogOpened, String> {
    Ok(core::DialogOpened {
        asker: asker(session, opened.speaker),
        asked: core_parts(&opened.parts)?,
    })
}

pub(crate) fn dialog_ended(session: SessionId, ended: api::DialogEnded) -> core::DialogEnded {
    core::DialogEnded {
        id: ended.id,
        asker: asker(session, ended.speaker),
        ended: match ended.ended {
            // One that cannot be read was given all the same.
            api::EndedWith::Answer { reads } => {
                let reads: Option<_> = reads.iter().map(|it| core_reads(it)).collect();
                reads.map_or(core::EndedWith::NotKnown, core::EndedWith::Given)
            }
            api::EndedWith::Nothing => core::EndedWith::Nothing,
            api::EndedWith::NotKnown => core::EndedWith::NotKnown,
        },
    }
}

/// The ways to read the answer to one part that are an answer. `None` when none is.
fn core_reads(reads: &[api::PartGiven]) -> Option<Vec<core::PartGiven>> {
    let reads = reads.iter().map(std::slice::from_ref);
    let reads: Vec<_> = reads
        .filter_map(|it| core_given(it).ok())
        .flatten()
        .collect();
    (!reads.is_empty()).then_some(reads)
}

/// An answer for each part, or which part has one that is none, and why.
pub(crate) fn core_given(given: &[api::PartGiven]) -> Result<Vec<core::PartGiven>, String> {
    let part = |(number, it): (usize, &api::PartGiven)| {
        let words = it.words.as_ref();
        let words = words.map(|it| core::OwnWords::new(it.as_str())).transpose();
        Ok(core::PartGiven {
            answers: it.answers.clone(),
            words: words.map_err(|error| format!("part {number}: {error}"))?,
        })
    };
    (1..).zip(given).map(part).collect()
}

pub(crate) fn asker(session: SessionId, speaker: api::Speaker) -> core::Asker {
    core::Asker {
        session,
        start: core::AgentStart::new(speaker.run),
        process: speaker.process,
        helper: speaker.helper,
        prompt: speaker.prompt,
        order: speaker.order,
    }
}

fn core_parts(parts: &[api::Part]) -> Result<core::Parts, String> {
    let part = |it: &api::Part| {
        let text = api::QuestionText::as_str;
        let choice =
            |it: &api::Choice| core::Choice::new(text(&it.answer), it.leads_to.as_ref().map(text));
        let part = core::Part::new(
            text(&it.text),
            it.title.as_ref().map(text),
            it.choices.iter().map(choice).collect(),
            it.recommends
                .map(|answer| core::Advice::Recommends { answer }),
            match it.pick {
                api::Pick::One => core::Pick::One,
                api::Pick::Several => core::Pick::Several,
            },
        );
        match it.is_cut {
            true => part.with_more_in_its_dialog(),
            false => part,
        }
    };
    core::Parts::new(parts.iter().map(part).collect()).map_err(|error| error.to_string())
}

pub(crate) fn ask_error(error: core::AskError) -> api::AskError {
    match error {
        core::AskError::Another { id } => api::AskError::Another { id },
        core::AskError::TooMany { most } => api::AskError::TooMany { most },
    }
}

pub(crate) fn answer_error(error: core::AnswerError) -> api::AnswerError {
    match error {
        core::AnswerError::NoSuchQuestion { id } => api::AnswerError::NoSuchQuestion { id },
        core::AnswerError::InItsTerminal { id } => api::AnswerError::InItsTerminal { id },
        core::AnswerError::Answered { id, given: sent } => api::AnswerError::Answered {
            id,
            given: given(&sent),
        },
        core::AnswerError::Over { id, how: ended } => api::AnswerError::Over {
            id,
            how: how(&ended),
        },
        core::AnswerError::NotGiven { id, error } => api::AnswerError::NotGiven {
            id,
            reason: error.to_string(),
        },
    }
}

pub(crate) fn waited(waited: core::Waited) -> api::Waited {
    match waited {
        core::Waited::Answered(it) => api::Waited::Answered { given: given(&it) },
        core::Waited::Over => api::Waited::Over,
        core::Waited::Open => api::Waited::Open,
        core::Waited::NotKnown => api::Waited::NotKnown,
    }
}
