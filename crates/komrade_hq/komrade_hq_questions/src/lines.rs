//! What the list has from top to bottom, in the table and next to a question: its headings with how many are under them, its
//! rows and its last lines.

use chrono::FixedOffset;
use komrade_hq_shell::Timestamp;

use crate::state::{Filter, QuestionsView, RowIs, RowView, Section};
use crate::words;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Line<'a> {
    /// So many of this group wait under it.
    Group(Section, usize),
    /// What was decided on a day is under it: so many, when they are all here.
    Day(String, Option<usize>),
    Row(&'a RowView),
    /// More is kept than is here.
    Older,
    /// So many are for later.
    Later(usize),
}

pub fn lines(view: &QuestionsView, now: Timestamp, zone: FixedOffset) -> Vec<Line<'_>> {
    let mut lines = Vec::new();
    // The heading that the rows are under, which waits for how many they are.
    let mut under: Option<(Heading, usize)> = None;
    let mut rows = Vec::new();
    for row in &view.rows {
        let heading = heading_of(row, now, zone);
        if under.as_ref().map(|(it, _)| it) != heading.as_ref() {
            lines.extend(under.take().map(|(it, many)| it.over(many)));
            lines.append(&mut rows);
            under = heading.map(|it| (it, 0));
        }
        if let Some((heading, many)) = &mut under {
            *many += usize::from(heading.counts(row));
        }
        rows.push(Line::Row(row));
    }
    let last = under.map(|(it, many)| match (it, view.has_older) {
        // The older ones may have more of the last day.
        (Heading::Day(day), true) => Line::Day(day, None),
        (it, _) => it.over(many),
    });
    lines.extend(last);
    lines.append(&mut rows);
    if view.has_older && view.filter == Filter::Decided {
        lines.push(Line::Older);
    }
    if view.for_later > 0 {
        lines.push(Line::Later(view.for_later));
    }
    lines
}

/// Which of `lines` has to be in sight for the row that I am at: over the first one is its heading.
pub fn place_of_the_selected(lines: &[Line<'_>], view: &QuestionsView) -> Option<usize> {
    let at = lines.iter().position(|it| match it {
        Line::Row(row) => view.selected.as_ref() == Some(&row.question.id),
        Line::Later(_) => view.is_at_later,
        Line::Group(..) | Line::Day(..) | Line::Older => false,
    })?;
    let is_the_first = !lines[..at].iter().any(|it| matches!(it, Line::Row(_)));
    Some(if is_the_first { 0 } else { at })
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Heading {
    Group(Section),
    Day(String),
}

fn heading_of(row: &RowView, now: Timestamp, zone: FixedOffset) -> Option<Heading> {
    match &row.is {
        RowIs::Decided(ended) => Some(Heading::Day(words::day(ended.at, now, zone))),
        RowIs::Open { .. } | RowIs::Left => row.section.map(Heading::Group),
    }
}

impl Heading {
    fn over<'a>(self, many: usize) -> Line<'a> {
        match self {
            Self::Group(section) => Line::Group(section, many),
            Self::Day(day) => Line::Day(day, Some(many)),
        }
    }

    /// A group counts what waits still.
    fn counts(&self, row: &RowView) -> bool {
        match self {
            Self::Group(_) => row.is_open(),
            Self::Day(_) => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeDelta;
    use komrade_questions_api::ReadLog;

    use super::*;
    use crate::fixtures;
    use crate::state::{QuestionsCommand, QuestionsInput, QuestionsState, Shown};

    fn now() -> Timestamp {
        Timestamp::UNIX_EPOCH + TimeDelta::days(10)
    }

    fn utc() -> FixedOffset {
        FixedOffset::east_opt(0).expect("it is a zone")
    }

    fn does(state: &mut QuestionsState, command: QuestionsCommand) {
        let later = now() + TimeDelta::seconds(5);
        state.handle(QuestionsInput::Command(command), later);
    }

    /// The headings and the last lines, without the rows.
    fn headings(state: &QuestionsState) -> Vec<Line<'_>> {
        let lines = lines(state.view(), now(), utc()).into_iter();
        lines.filter(|it| !matches!(it, Line::Row(_))).collect()
    }

    #[test]
    fn each_group_says_how_many_wait_in_it_and_one_that_i_answered_waits_no_more() {
        let mut state = QuestionsState::default();
        state.handle(fixtures::live_at(now()), now());
        let open = fixtures::open_at(now());
        state.handle(QuestionsInput::Open(open), now());
        state.handle(QuestionsInput::Shown(Shown::List), now());
        let groups = |first| {
            [
                Line::Group(Section::HoldsSomethingUp, first),
                Line::Group(Section::StandsStill, 8),
                Line::Group(Section::CanWait, 1),
            ]
        };
        assert_eq!(headings(&state), groups(2));

        let place = |state: &QuestionsState| {
            let lines = lines(state.view(), now(), utc());
            place_of_the_selected(&lines, state.view())
        };
        assert_eq!(place(&state), Some(0), "the heading is over the first row");
        does(&mut state, QuestionsCommand::GoOn);
        state.handle(
            QuestionsInput::Command(QuestionsCommand::Choose(1)),
            now() + TimeDelta::seconds(9),
        );
        assert_eq!(headings(&state), groups(1));
        assert_eq!(place(&state), Some(2));
    }

    #[test]
    fn a_day_says_how_many_it_has_once_all_of_them_are_here() {
        let mut state = QuestionsState::default();
        state.handle(fixtures::live_at(now()), now());
        state.handle(QuestionsInput::Open(Vec::new()), now());
        state.handle(QuestionsInput::Shown(Shown::List), now());
        does(&mut state, QuestionsCommand::Show(Filter::Decided));
        let first = ReadLog::default();
        let said = fixtures::log_at(now(), &first);
        let read = QuestionsInput::LogRead { read: first, said };
        state.handle(read, now());
        let day = |name: &str, many| Line::Day(name.to_owned(), many);
        let some = [day("Today", Some(3)), day("Yesterday", None), Line::Older];
        assert_eq!(headings(&state), some);

        let before = state.view().rows.last().map(|it| it.question.id.clone());
        let Some(crate::ItemId::Question(before)) = before else {
            panic!("the last one is a question")
        };
        does(&mut state, QuestionsCommand::ShowOlder);
        let read = ReadLog {
            before: Some(before),
        };
        let said = fixtures::log_at(now(), &read);
        state.handle(QuestionsInput::LogRead { read, said }, now());
        let headings = headings(&state);
        assert_eq!(headings[1], day("Yesterday", Some(4)));
        assert!(matches!(headings[2], Line::Day(_, Some(2))));
        assert_eq!(headings.len(), 3);
    }
}
