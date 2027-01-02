//! The questions as the wire has them.

use komrade_kernel::{QuestionId, SessionAddress, SessionId};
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

pub(crate) fn delete_error(error: core::DeleteError) -> api::DeleteQuestionError {
    match error {
        core::DeleteError::NoSuchQuestion { id } => api::DeleteQuestionError::NoSuchQuestion { id },
        core::DeleteError::Open { id } => api::DeleteQuestionError::Open { id },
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

/// How much of the code of a question is told.
#[derive(Debug, Clone, Copy)]
enum CodeIs {
    Whole,
    /// Without its lines: many questions that ended are told at once.
    ItsPlace,
}

/// The question `id` as it is known without its store.
pub(crate) fn one_question(
    questions: &core::Questions,
    id: &QuestionId,
) -> Option<api::OneQuestion> {
    let open = questions.open_one(id).map(|it| api::OneQuestion::Open {
        question: Box::new(open_question(it)),
    });
    open.or_else(|| {
        questions.over_one(id).map(|it| api::OneQuestion::Over {
            over: Box::new(whole_over(it)),
        })
    })
}

pub(crate) fn one_of_the_log(row: core::LogRow) -> api::OneQuestion {
    match row {
        core::LogRow::Over(it) => api::OneQuestion::Over {
            over: Box::new(whole_over(&it)),
        },
        core::LogRow::Unreadable { reason, .. } => api::OneQuestion::Unreadable { reason },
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
            core::StandsStillOn::Mail => api::StandsStillOn::Mail,
            core::StandsStillOn::NotSaid => api::StandsStillOn::NotSaid,
        },
        wants: it
            .wants
            .as_ref()
            .map(|it| api::QuestionText::new(it.as_str())),
        since: it.since,
    };
    all.iter().map(one).collect()
}

pub(crate) fn open_question(open: &core::OpenQuestion) -> api::OpenQuestion {
    api::OpenQuestion {
        question: question(&open.question, CodeIs::Whole),
        sent: open.sent.as_ref().map(sent),
        answered: match open.answered {
            core::AnsweredWhere::Here => api::AnsweredWhere::Here,
            core::AnsweredWhere::InItsTerminal => api::AnsweredWhere::InItsTerminal,
        },
    }
}

/// One that ended, for a list of them.
pub(crate) fn over(over: &core::Over) -> api::Over {
    over_with(over, CodeIs::ItsPlace)
}

fn whole_over(over: &core::Over) -> api::Over {
    over_with(over, CodeIs::Whole)
}

fn over_with(over: &core::Over, code_is: CodeIs) -> api::Over {
    api::Over {
        question: question(&over.question, code_is),
        sent: over.sent.as_ref().map(sent),
        how: how(&over.how),
        at: over.at,
        changes: over.changes.iter().map(change).collect(),
    }
}

fn change(change: &core::Change) -> api::Change {
    api::Change {
        sent: sent(&change.sent),
        reached: match change.reached {
            core::Reached::NotYet => api::Reached::NotYet,
            core::Reached::ItsSession => api::Reached::ItsSession,
            core::Reached::ItsMailbox => api::Reached::ItsMailbox,
            core::Reached::Nobody => api::Reached::Nobody,
        },
    }
}

pub(crate) fn answered(answered: &core::Answered) -> api::Answered {
    match answered {
        core::Answered::Open(question) => api::Answered::Open {
            question: Box::new(open_question(question)),
        },
        core::Answered::Changed(it) => api::Answered::Changed {
            over: Box::new(over(it)),
        },
    }
}

fn question_ref(of: &core::QuestionRef) -> api::QuestionRef {
    match of {
        core::QuestionRef::PullRequest { repository, number } => api::QuestionRef::PullRequest {
            repository: repository.clone(),
            number: *number,
        },
        core::QuestionRef::Ticket { key } => api::QuestionRef::Ticket { key: key.clone() },
    }
}

/// A question for the session that asked it.
pub(crate) fn own_question(own: &core::Question) -> api::Question {
    question(own, CodeIs::ItsPlace)
}

fn question(question: &core::Question, code_is: CodeIs) -> api::Question {
    let core::Asked::Choice(parts) = &question.asked;
    api::Question {
        id: question.id.clone(),
        asker: api::Asker {
            session: question.asker.session.clone(),
            address: question.address.clone(),
            helper: question.asker.helper.clone(),
        },
        standing: match question.asker.standing {
            core::Standing::StandsStill => api::Standing::StandsStill,
            core::Standing::WorksOn => api::Standing::WorksOn,
        },
        refs: question.refs.iter().map(question_ref).collect(),
        asked: api::Asked::Choice {
            parts: parts.iter().map(part).collect(),
        },
        facts: facts(&question.facts),
        code: question
            .code
            .iter()
            .flat_map(core::Code::iter)
            .map(|it| code_piece(it, code_is))
            .collect(),
        asked_at: question.asked_at,
    }
}

fn code_piece(piece: &core::CodePiece, code_is: CodeIs) -> api::CodePiece {
    api::CodePiece {
        place: api::CodePlace {
            repository: piece.repository().cloned(),
            path: piece.path().as_str().to_owned(),
            from: match piece.from() {
                core::CodeFrom::Commit(commit) => api::CodeFrom::Commit {
                    commit: commit.clone(),
                },
                core::CodeFrom::NotCommitted => api::CodeFrom::NotCommitted,
            },
            first: piece.first(),
        },
        lines: match code_is {
            CodeIs::Whole => api::CodeLines::Here {
                text: piece.lines().map(api::QuestionText::new).collect(),
                shown: match piece.lines_are() {
                    core::CodeLines::AsRead => api::CodeShown::AsRead,
                    core::CodeLines::Cleaned => api::CodeShown::Cleaned,
                },
            },
            CodeIs::ItsPlace => api::CodeLines::LeftOut {
                count: piece.lines().len(),
            },
        },
    }
}

/// The code of a question that is asked, or why it is none. The path is not repeated.
fn core_code(pieces: Vec<api::AskedCode>) -> Result<Option<core::Code>, String> {
    if pieces.is_empty() {
        return Ok(None);
    }
    let pieces = pieces.into_iter().map(core_code_piece);
    let pieces = pieces.collect::<Result<_, _>>()?;
    let code = core::Code::new(pieces).map_err(|error| error.to_string())?;
    Ok(Some(code))
}

fn core_code_piece(piece: api::AskedCode) -> Result<core::CodePiece, String> {
    let api::AskedCode { place, lines } = piece;
    let path = core::CodePath::new(&place.path).map_err(|error| error.to_string())?;
    let from = match place.from {
        api::CodeFrom::Commit { commit } => core::CodeFrom::Commit(commit),
        api::CodeFrom::NotCommitted => core::CodeFrom::NotCommitted,
        api::CodeFrom::Unknown => {
            return Err("this daemon does not know where its code was read".to_owned());
        }
    };
    let lines = lines.iter().map(api::QuestionText::as_str);
    core::CodePiece::new(place.repository, path, from, place.first, lines)
        .map_err(|error| error.to_string())
}

fn text(line: &core::Line) -> api::QuestionText {
    api::QuestionText::new(line.as_str())
}

fn facts(facts: &core::Facts) -> api::Facts {
    api::Facts {
        holds_up: facts.holds_up().map(text),
        without_an_answer: facts.without_an_answer().map(text),
        undoing: facts.undoing().map(|it| match it {
            core::Undoing::CanBeUndone => api::Undoing::CanBeUndone,
            core::Undoing::Final => api::Undoing::Final,
        }),
    }
}

fn part(part: &core::Part) -> api::Part {
    let choice = |it: &core::Choice| api::Choice {
        answer: text(it.answer()),
        leads_to: it.leads_to().map(text),
    };
    api::Part {
        text: text(part.text()),
        title: part.title().map(text),
        background: part.background().map(text),
        choices: part.choices().iter().map(choice).collect(),
        advice: part.advice().map(|advice| match advice {
            core::Advice::Recommends { answer, why } => api::Advice::Recommends {
                answer: *answer,
                why: why.as_ref().map(text),
            },
            core::Advice::Nothing { why } => api::Advice::Nothing { why: text(why) },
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
        core::How::InItsMailbox => api::How::InItsMailbox,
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

/// Whether `text` is shown whole. Whoever asks with a command can write it shorter, and is told so.
fn is_short(what: &str, text: &api::QuestionText, most: usize) -> Result<(), String> {
    match text.as_str().chars().count() {
        given if given > most => Err(format!(
            "{what} is at most {most} characters, and this one has {given}. Write it shorter"
        )),
        _ => Ok(()),
    }
}

fn fits(part: &api::Part) -> Result<(), String> {
    is_short("the question", &part.text, core::Part::LONGEST)?;
    if let Some(background) = &part.background {
        is_short("the body", background, core::Part::BACKGROUND_LONGEST)?;
    }
    for choice in &part.choices {
        is_short("an answer", &choice.answer, core::Choice::LONGEST)?;
        if let Some(leads_to) = &choice.leads_to {
            let what = "what an answer leads to";
            is_short(what, leads_to, core::Choice::LEADS_TO_LONGEST)?;
        }
    }
    match &part.advice {
        Some(api::Advice::Recommends { why: Some(why), .. } | api::Advice::Nothing { why }) => {
            is_short(
                "the reason of what you recommend",
                why,
                core::Advice::WHY_LONGEST,
            )
        }
        Some(api::Advice::Recommends { why: None, .. } | api::Advice::Unknown) | None => Ok(()),
    }
}

fn facts_fit(facts: &api::Facts) -> Result<(), String> {
    let said = [
        ("what waits for the answer", &facts.holds_up),
        ("what happens without an answer", &facts.without_an_answer),
    ];
    said.into_iter().try_for_each(|(what, text)| match text {
        Some(text) => is_short(what, text, core::Facts::LONGEST),
        None => Ok(()),
    })
}

/// What `session` asks, or why it is no question.
pub(crate) fn ask(
    session: SessionId,
    address: Option<SessionAddress>,
    ask: api::Ask,
) -> Result<core::Ask, String> {
    let parts = match ask.asked {
        api::Asked::Choice { parts } => {
            let taken = core_parts(&parts)?;
            // A dialog has the whole of it, and is taken all the same.
            if ask.standing == api::Standing::WorksOn {
                parts.iter().try_for_each(fits)?;
                facts_fit(&ask.facts)?;
            }
            taken
        }
        api::Asked::Unknown => return Err("this daemon does not know what it asks".to_owned()),
    };
    Ok(core::Ask {
        id: ask.id,
        asker: core::Asker {
            standing: match ask.standing {
                api::Standing::StandsStill => core::Standing::StandsStill,
                api::Standing::WorksOn => core::Standing::WorksOn,
                api::Standing::Unknown => {
                    return Err("this daemon does not know what its agent does".to_owned());
                }
            },
            ..asker(session, ask.speaker)
        },
        address,
        asked: core::Asked::Choice(parts),
        facts: core_facts(&ask.facts)?,
        code: core_code(ask.code)?,
        asked_at: ask.asked_at,
        answered: match ask.answered {
            api::AnsweredWhere::Here => core::AnsweredWhere::Here,
            api::AnsweredWhere::InItsTerminal => core::AnsweredWhere::InItsTerminal,
        },
        ticket: ask.ticket,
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
        at: ended.at,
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

/// Whoever has a dialog.
pub(crate) fn asker(session: SessionId, speaker: api::Speaker) -> core::Asker {
    core::Asker {
        session,
        start: core::AgentStart::new(speaker.run),
        standing: core::Standing::StandsStill,
        process: speaker.process,
        helper: speaker.helper,
        prompt: speaker.prompt,
        order: speaker.order,
    }
}

/// What this daemon does not know is refused: I would decide without it.
fn core_facts(facts: &api::Facts) -> Result<core::Facts, String> {
    let undoing = match facts.undoing {
        None => None,
        Some(api::Undoing::CanBeUndone) => Some(core::Undoing::CanBeUndone),
        Some(api::Undoing::Final) => Some(core::Undoing::Final),
        Some(api::Undoing::Unknown) => {
            return Err("this daemon does not know what it says of undoing it".to_owned());
        }
    };
    let text = api::QuestionText::as_str;
    Ok(core::Facts::new(
        facts.holds_up.as_ref().map(text),
        facts.without_an_answer.as_ref().map(text),
        undoing,
    ))
}

fn core_advice(advice: &api::Advice) -> Result<Option<core::Advice>, String> {
    match advice {
        api::Advice::Recommends { answer, why } => {
            let why = why.as_ref().map(api::QuestionText::as_str);
            Ok(Some(core::Advice::recommends(*answer, why)))
        }
        api::Advice::Nothing { why } => Ok(core::Advice::nothing(why.as_str())),
        api::Advice::Unknown => Err("this daemon does not know what it recommends".to_owned()),
    }
}

fn core_parts(parts: &[api::Part]) -> Result<core::Parts, String> {
    let part = |it: &api::Part| {
        let text = api::QuestionText::as_str;
        let choice =
            |it: &api::Choice| core::Choice::new(text(&it.answer), it.leads_to.as_ref().map(text));
        let advice = it.advice.as_ref().map(core_advice).transpose()?;
        let part = core::Part::new(
            text(&it.text),
            it.title.as_ref().map(text),
            it.choices.iter().map(choice).collect(),
            advice.flatten(),
            match it.pick {
                api::Pick::One => core::Pick::One,
                api::Pick::Several => core::Pick::Several,
            },
        );
        let part = match &it.background {
            Some(background) => part.with_background(background.as_str()),
            None => part,
        };
        Ok::<_, String>(match it.is_cut {
            true => part.with_more_in_its_dialog(),
            false => part,
        })
    };
    let parts = parts.iter().map(part).collect::<Result<_, _>>()?;
    core::Parts::new(parts).map_err(|error| error.to_string())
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
        core::AnswerError::NotTheLast { id, last } => api::AnswerError::NotTheLast {
            id,
            last: last.as_ref().map(sent),
        },
        core::AnswerError::Final { id } => api::AnswerError::Final { id },
        core::AnswerError::SessionEnded { id } => api::AnswerError::SessionEnded { id },
        core::AnswerError::NoMailbox { id } => api::AnswerError::NoMailbox { id },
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
        core::Waited::UnknownQuestion => api::Waited::UnknownQuestion,
    }
}
