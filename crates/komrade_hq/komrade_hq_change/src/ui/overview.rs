//! The parts of the overview of a change, each drawn by itself: what names the pull request, why it may be old, its
//! stack, its checks, its description and what happened.
//!
//! No part knows where it stands: whoever lays the overview out puts them one under the other or side by side. A part of
//! many rows is a list of them, so that only those in sight need to be drawn.

use std::rc::Rc;

use gpui::{
    AnyElement, App, Div, ElementId, Font, FontStyle, FontWeight, Hsla, InteractiveText,
    SharedString, Stateful, StrikethroughStyle, StyledText, TextRun, UnderlineStyle, Window, div,
    font, prelude::*, px, relative,
};
use gpui_component::tooltip::Tooltip;
use komrade_hq_shell::Connection;
use komrade_hq_theme::bits::kbd;
use komrade_hq_theme::{Icon, Theme};
use komrade_review_api::{CheckState, Checks, ForgeVerdict, Timestamp};

use crate::overview::{
    Age, CheckLine, ChecksSaid, Did, Entry, InStack, Notice, OverviewCommand, OverviewView, Passed,
    Place, SaidView, StackLine, Writing, words,
};
use crate::prose::{Block, From, Marker, Span, WebPage, What};

/// What a click does: it runs a command of the overview.
pub type Run = Rc<dyn Fn(OverviewCommand, &mut Window, &mut App)>;

/// Up to how many checks each has a piece of the bar of its own.
const PIECES: u32 = 24;

const BAR_HEIGHT: f32 = 6.;

/// How far one step sets a block in.
const INDENT: f32 = 18.;

/// How much of its colour a sign keeps that may be out of date.
const FADED: f32 = 0.5;

/// What every part is drawn with.
#[derive(Clone, Copy)]
pub struct Look<'a> {
    pub view: &'a OverviewView,
    /// How the stream of the change stands.
    pub stream: Connection,
    pub now: Timestamp,
    pub theme: &'a Theme,
    pub run: &'a Run,
}

impl Look<'_> {
    fn is_at(&self, place: &Place) -> bool {
        self.view.place.as_ref() == Some(place)
    }

    /// The colour of a sign, which fades when it may be out of date.
    fn sign(&self, colour: Hsla) -> Hsla {
        match self.view.said.as_ref().map(|said| said.age) {
            Some(Age::Old) => colour.opacity(FADED),
            Some(Age::Current) | None => colour,
        }
    }

    /// A row that I can be at, which a click goes to, and does `also`.
    fn row(
        &self,
        id: impl Into<ElementId>,
        place: Place,
        also: Option<OverviewCommand>,
    ) -> Stateful<Div> {
        let theme = self.theme;
        let is_at = self.is_at(&place);
        let run = Rc::clone(self.run);
        let hover = theme.hover;
        div()
            .id(id)
            .flex()
            .gap(px(12.))
            .px(px(12.))
            .py(px(7.))
            .rounded(px(7.))
            .when(is_at, |it| it.bg(theme.select))
            .when(!is_at, |it| it.hover(move |it| it.bg(hover)))
            .on_click(move |_, window, cx| {
                run(
                    OverviewCommand::GoTo {
                        place: place.clone(),
                    },
                    window,
                    cx,
                );
                if let Some(also) = also.clone() {
                    run(also, window, cx);
                }
            })
    }
}

/// What names the pull request, and when its forge said the rest.
pub fn head(look: &Look<'_>) -> Div {
    let theme = look.theme;
    let quiet = |says: String| div().text_color(theme.muted).child(says);
    let when = look.view.said.as_ref().map(|said| {
        let colour = match said.age {
            Age::Current => theme.faint,
            Age::Old => theme.orange,
        };
        let says = words::read(said.at, look.now);
        div().flex_none().text_color(colour).child(says)
    });
    let opened = look.view.said.as_ref().map(|it| &it.said.opened);
    let Some(line) = &look.view.pull_request else {
        return div().flex().justify_end().children(when);
    };
    let (icon, colour) = pull_request_sign(line.draft, theme);
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(icon.in_colour(colour))
                .child(quiet(format!("#{}", line.number)).flex_1())
                .children(when),
        )
        .child(
            div()
                .text_size(px(20.))
                .line_height(px(27.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(line.title.clone()),
        )
        .child(quiet(words::by_whom(line, opened, look.now)))
}

fn pull_request_sign(draft: bool, theme: &Theme) -> (Icon, Hsla) {
    match draft {
        true => (Icon::Draft, theme.muted),
        false => (Icon::PullRequest, theme.green),
    }
}

/// Why there is nothing, or nothing new, of its forge.
pub fn notice(look: &Look<'_>) -> Option<Div> {
    let theme = look.theme;
    let notice = look.view.notice.as_ref()?;
    let (line, under) = words::notice(notice, look.stream);
    let colour = match notice {
        Notice::NotRead(_) => theme.orange,
        Notice::NotSaid | Notice::NoPullRequest | Notice::NotTold | Notice::Reading => theme.muted,
    };
    Some(
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(12.))
            .py(px(10.))
            .when(matches!(notice, Notice::NotRead(_)), |it| {
                it.bg(theme.orange_soft)
            })
            .child(div().flex_none().child(Icon::Alert.in_colour(colour)))
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(line),
            )
            .child(div().min_w_0().text_color(theme.muted).child(under)),
    )
}

/// The head of a part: its name, and what stands next to it.
fn heading(name: &'static str) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(div().font_weight(FontWeight::SEMIBOLD).child(name))
}

/// The place of the change in its stack, when it is in one.
pub fn stack(look: &Look<'_>) -> Option<Stateful<Div>> {
    let theme = look.theme;
    let place = &look.view.stack.as_ref()?.place;
    let says = div()
        .flex_1()
        .text_color(theme.muted)
        .child(words::stack(place));
    let head = heading("Stack").flex_1().child(says).child(kbd("S", theme));
    Some(look.row("overview-stack", Place::Stack, None).child(head))
}

/// The changes of its stack, from the trunk up, each on a row.
pub fn stack_changes(look: &Look<'_>) -> Vec<AnyElement> {
    let stack = look.view.stack.iter().flat_map(|it| &it.changes);
    stack
        .map(|line| stacked(line, look).into_any_element())
        .collect()
}

fn stacked(line: &StackLine, look: &Look<'_>) -> Div {
    let theme = look.theme;
    let pull_request = line.change.pull_request.as_ref();
    let (icon, colour) = pull_request.map_or((Icon::Branch, theme.muted), |it| {
        pull_request_sign(it.draft, theme)
    });
    let title = pull_request.map_or(&line.change.branch, |it| &it.title);
    let checks = pull_request.map(|it| checks_sign(it.checks, theme));
    let number = pull_request.map(|it| format!("#{}", it.number));
    let is_here = line.is == InStack::Here;
    div()
        .flex()
        .items_center()
        .gap(px(12.))
        .px(px(12.))
        .py(px(7.))
        .rounded(px(7.))
        .when(is_here, |it| it.bg(theme.raised))
        .child(icon.in_colour(look.sign(colour)))
        .children(number.map(|it| div().flex_none().text_color(theme.muted).child(it)))
        .child(div().flex_1().min_w_0().truncate().child(title.clone()))
        .children(
            words::in_stack(line.is)
                .map(|says| div().flex_none().text_color(theme.accent_text).child(says)),
        )
        .children(checks.map(|(icon, colour)| icon.in_colour(look.sign(colour))))
}

/// How the checks of a pull request stand, by the worst of them.
fn checks_sign(checks: Checks, theme: &Theme) -> (Icon, Hsla) {
    match checks {
        Checks { failed: 1.., .. } => (Icon::Failed, theme.red),
        Checks { running: 1.., .. } => (Icon::Running, theme.orange),
        Checks { passed: 1.., .. } => (Icon::Check, theme.green),
        Checks { .. } => (Icon::NoChecks, theme.faint),
    }
}

/// The head of the checks: how many of them stand how, and a bar of them.
pub fn checks_head(look: &Look<'_>) -> Option<Div> {
    let theme = look.theme;
    let said = look.view.said.as_ref()?;
    let parts = words::checks(&said.said.checks)
        .into_iter()
        .map(|(state, says)| {
            let colour = match state {
                Some(CheckState::Failed) => look.sign(theme.red),
                Some(CheckState::Running) => look.sign(theme.orange),
                Some(CheckState::Passed) | None => theme.muted,
            };
            div().flex_none().text_color(colour).child(says)
        });
    let of = words::checks_are(&said.checks_are);
    let of = of.map(|says| {
        div()
            .min_w_0()
            .truncate()
            .text_color(theme.orange)
            .child(says)
    });
    let bar = match &said.said.checks {
        ChecksSaid::Known { counts, .. } => bar(*counts, look),
        ChecksSaid::NotSaid => None,
    };
    let head = heading("Checks").children(parts).children(of);
    Some(head.child(div().flex_1()).children(bar))
}

/// The checks as a bar, the ones that failed at its left.
fn bar(counts: Checks, look: &Look<'_>) -> Option<Div> {
    let theme = look.theme;
    let all = counts.passed + counts.failed + counts.running;
    let of = [
        (counts.failed, theme.red),
        (counts.running, theme.orange),
        (counts.passed, theme.green),
    ];
    let piece = |colour| div().h_full().rounded(px(1.)).bg(look.sign(colour));
    let pieces: Vec<Div> = match all {
        0 => return None,
        1..=PIECES => {
            let each = |(count, colour)| (0..count).map(move |_| piece(colour).flex_1());
            of.into_iter().flat_map(each).collect()
        }
        _ => {
            let there = of.into_iter().filter(|(count, _)| *count > 0);
            let share = |count: u32| relative(count as f32 / all as f32);
            there
                .map(|(count, colour)| piece(colour).w(share(count)))
                .collect()
        }
    };
    let bar = div()
        .flex()
        .flex_none()
        .gap(px(2.))
        .w(px(140.))
        .h(px(BAR_HEIGHT));
    Some(bar.children(pieces))
}

/// The checks, one on each row: what failed, what still runs, and then what passed as one row or each.
pub fn checks(look: &Look<'_>) -> Vec<AnyElement> {
    let Some(SaidView {
        said,
        passed: shown,
        ..
    }) = &look.view.said
    else {
        return Vec::new();
    };
    let ChecksSaid::Known { open, passed, .. } = &said.checks else {
        return Vec::new();
    };
    let row = |(at, line): (usize, &CheckLine)| check(at, line, look).into_any_element();
    let mut rows: Vec<AnyElement> = open.iter().enumerate().map(row).collect();
    if !passed.is_empty() {
        let theme = look.theme;
        let arrow = match shown {
            Passed::Counted => Icon::Chevron,
            Passed::Listed => Icon::ChevronDown,
        };
        let toggle = Some(OverviewCommand::TogglePassed);
        let line = look
            .row("overview-passed", Place::Passed, toggle)
            .cursor_pointer()
            .text_color(theme.muted)
            .child(arrow.in_colour(theme.muted))
            .child(words::passed(passed.len()));
        rows.push(line.into_any_element());
    }
    if *shown == Passed::Listed {
        let after = passed.iter().enumerate();
        rows.extend(after.map(|(at, line)| row((open.len() + at, line))));
    }
    rows
}

fn check(at: usize, line: &CheckLine, look: &Look<'_>) -> Stateful<Div> {
    let theme = look.theme;
    let (icon, colour) = match line.state {
        CheckState::Passed => (Icon::Check, theme.green),
        CheckState::Failed => (Icon::Failed, theme.red),
        CheckState::Running => (Icon::Running, theme.orange),
    };
    let colour = look.sign(colour);
    let opens = line
        .page
        .clone()
        .map(|page| OverviewCommand::OpenPage { page });
    let leads_out = opens.is_some();
    look.row(("overview-check", at), line.place(), opens)
        .items_center()
        .when(leads_out, |it| it.cursor_pointer())
        .child(icon.in_colour(colour))
        .child(div().flex_1().min_w_0().truncate().child(line.name.clone()))
        .child(
            div()
                .flex_none()
                .text_color(colour)
                .child(words::check(line.state)),
        )
        .children(leads_out.then(|| Icon::LeadsOut.in_colour(theme.faint)))
}

/// The description, one block on each row.
pub fn description(look: &Look<'_>) -> Vec<AnyElement> {
    let said = look.view.said.as_ref();
    said.map_or_else(Vec::new, |it| {
        writing("overview-description", &it.said.description, look)
    })
}

/// What happened, the newest first: each on a row, with what somebody wrote under it.
pub fn timeline(look: &Look<'_>) -> Vec<AnyElement> {
    let Some(said) = &look.view.said else {
        return Vec::new();
    };
    let rows = said.said.entries.iter().enumerate();
    let mut rows: Vec<AnyElement> = rows
        .map(|(at, it)| entry(at, it, look).into_any_element())
        .collect();
    rows.extend(words::left_out(said.said.entries_left_out).map(|says| {
        let line = div().px(px(12.)).text_color(look.theme.faint).child(says);
        line.into_any_element()
    }));
    let last = said.said.entries.len();
    rows.push(entry(last, &said.said.opened, look).into_any_element());
    rows
}

fn entry(at: usize, entry: &Entry, look: &Look<'_>) -> Stateful<Div> {
    let theme = look.theme;
    let (icon, colour) = sign_of(&entry.what, theme);
    let line = div()
        .flex()
        .gap(px(6.))
        .child(
            div()
                .flex_none()
                .font_weight(FontWeight::SEMIBOLD)
                .child(words::who(entry).to_owned()),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_color(theme.muted)
                .child(words::did(&entry.what)),
        )
        .child(
            div()
                .flex_none()
                .text_color(theme.faint)
                .child(words::age(entry.at, look.now)),
        );
    let id = SharedString::from(format!("overview-entry-{at}"));
    look.row(id.clone(), Place::Entry(entry.id.clone()), None)
        .items_start()
        .child(div().flex_none().pt(px(2.)).child(icon.in_colour(colour)))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(4.))
                .child(line)
                .children(writing(&id, &entry.text, look)),
        )
}

fn sign_of(did: &Did, theme: &Theme) -> (Icon, Hsla) {
    match did {
        Did::Opened => (Icon::PullRequest, theme.green),
        Did::Commits { .. } | Did::Pushed { .. } => (Icon::Pushed, theme.muted),
        Did::Commented => (Icon::Comment, theme.muted),
        Did::Reviewed { verdict, .. } => match verdict {
            ForgeVerdict::Approved => (Icon::Check, theme.green),
            ForgeVerdict::RequestedChanges => (Icon::Alert, theme.orange),
            ForgeVerdict::Commented | ForgeVerdict::Dismissed => (Icon::Comment, theme.muted),
        },
        Did::Merged { .. } => (Icon::PullRequest, theme.purple),
    }
}

/// What somebody wrote, one block on each row, and that there is more of it when it was cut. `id` names it among the
/// others in the window.
fn writing(id: &str, writing: &Writing, look: &Look<'_>) -> Vec<AnyElement> {
    let blocks = writing.blocks().iter().enumerate();
    let mut rows: Vec<AnyElement> = blocks
        .map(|(at, it)| block(&format!("{id}-{at}"), it, look).into_any_element())
        .collect();
    rows.extend(words::cut(writing.shown).map(|says| {
        let line = div().text_color(look.theme.faint).child(says);
        line.into_any_element()
    }));
    rows
}

fn block(id: &str, block: &Block, look: &Look<'_>) -> Div {
    let theme = look.theme;
    let colour = match block.from {
        From::TheWriter => theme.text_2,
        From::Quoted => theme.muted,
    };
    let words = |text: &[Span], weight| line(id, text, colour, weight, look);
    let drawn = match &block.what {
        What::Text(text) => div().child(words(text, FontWeight::NORMAL)),
        What::Heading(text) => div()
            .pt(px(6.))
            .text_size(px(15.))
            .child(words(text, FontWeight::SEMIBOLD)),
        What::Item { marker, text } => div()
            .flex()
            .gap(px(8.))
            .child(
                div()
                    .flex_none()
                    .text_color(theme.muted)
                    .child(sign(*marker)),
            )
            .child(div().min_w_0().child(words(text, FontWeight::NORMAL))),
        What::Code(code) => div()
            .p(px(10.))
            .rounded(px(7.))
            .bg(theme.panel_2)
            .font_family(theme.mono.clone())
            .text_size(theme.code_size)
            .text_color(theme.text_2)
            .child(code.as_str().to_owned()),
        What::Columns(cells) => row(id, cells, FontWeight::SEMIBOLD, colour, look),
        What::Row(cells) => row(id, cells, FontWeight::NORMAL, colour, look),
        What::Rule => div().my(px(6.)).h(px(1.)).bg(theme.line),
    };
    let quoted = block.from == From::Quoted;
    div()
        .ml(px(INDENT * block.indent as f32))
        .when(quoted, |it| {
            it.pl(px(10.)).border_l_2().border_color(theme.line_2)
        })
        .child(drawn)
}

fn sign(marker: Marker) -> String {
    match marker {
        Marker::Bullet => "•".to_owned(),
        Marker::Number(number) => format!("{number}."),
        Marker::ToDo => "☐".to_owned(),
        Marker::Done => "☑".to_owned(),
    }
}

/// A row of a table, whose cells are as wide as each other.
fn row(id: &str, cells: &[Vec<Span>], weight: FontWeight, colour: Hsla, look: &Look<'_>) -> Div {
    let cell = |(at, text): (usize, &Vec<Span>)| {
        let words = line(&format!("{id}-{at}"), text, colour, weight, look);
        div().flex_1().min_w_0().child(words)
    };
    div()
        .flex()
        .gap(px(12.))
        .py(px(3.))
        .border_b_1()
        .border_color(look.theme.line)
        .children(cells.iter().enumerate().map(cell))
}

/// Words with their marks. A click on a link opens its page, and the mouse on it says which one that is.
fn line(
    id: &str,
    text: &[Span],
    colour: Hsla,
    weight: FontWeight,
    look: &Look<'_>,
) -> InteractiveText {
    let theme = look.theme;
    let mut says = String::new();
    let mut runs = Vec::new();
    let mut links = Vec::new();
    let mut pages: Vec<WebPage> = Vec::new();
    for span in text {
        let start = says.len();
        says.push_str(span.text.as_str());
        if let Some(page) = &span.page {
            links.push(start..says.len());
            pages.push(page.clone());
        }
        runs.push(run_of(span, colour, weight, theme));
    }
    let run = Rc::clone(look.run);
    let of_a_click = pages.clone();
    let (ranges, says) = (links.clone(), SharedString::from(says));
    InteractiveText::new(
        SharedString::from(id.to_owned()),
        StyledText::new(says).with_runs(runs),
    )
    .on_click(links, move |at, window, cx| {
        // The row under it would go there too, and does something else with a click.
        cx.stop_propagation();
        if let Some(page) = of_a_click.get(at).cloned() {
            run(OverviewCommand::OpenPage { page }, window, cx);
        }
    })
    .tooltip(move |character, window, cx| {
        let at = ranges.iter().position(|it| it.contains(&character))?;
        let page = SharedString::from(pages.get(at)?.as_str().to_owned());
        Some(Tooltip::new(page).build(window, cx))
    })
}

fn run_of(span: &Span, colour: Hsla, weight: FontWeight, theme: &Theme) -> TextRun {
    let style = span.style;
    let family = if style.code { &theme.mono } else { &theme.sans };
    let colour = if span.page.is_some() {
        theme.accent_text
    } else {
        colour
    };
    TextRun {
        len: span.text.as_str().len(),
        font: Font {
            weight: if style.strong {
                FontWeight::BOLD
            } else {
                weight
            },
            style: if style.emphasis {
                FontStyle::Italic
            } else {
                FontStyle::Normal
            },
            ..font(family.clone())
        },
        color: colour,
        background_color: style.code.then_some(theme.raised),
        underline: None::<UnderlineStyle>,
        strikethrough: style.struck.then(|| StrikethroughStyle {
            thickness: px(1.),
            color: Some(colour),
        }),
    }
}
