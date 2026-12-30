//! The parts of the overview of a change, each drawn by itself: what names the pull request, why it may be old, its
//! stack, its checks, its description and what happened.
//!
//! [`row`] draws one row of a part, and [`frame`] says where the parts stand.

pub(super) mod frame;

use std::ops::Range;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, Div, Font, FontStyle, FontWeight, Hsla, InteractiveText, Pixels,
    SharedString, Stateful, StrikethroughStyle, StyledText, TextRun, UnderlineStyle, Window,
    canvas, div, fill, font, linear_color_stop, linear_gradient, point, prelude::*, px, relative,
    size,
};
use gpui_component::tooltip::Tooltip;
use komrade_hq_shell::Connection;
use komrade_hq_theme::bits::kbd;
use komrade_hq_theme::{Icon, Theme};
use komrade_review_api::{CheckState, Checks, ForgeVerdict, Timestamp};

use crate::options::OverviewLayout;
use crate::overview::{
    Age, CheckLine, ChecksSaid, Did, Entry, InStack, Notice, OverviewCommand, OverviewView, Passed,
    Place, Row, words,
};
use crate::prose::{Block, From, Marker, Span, WebPage, What};

/// What a click does: it runs a command of the overview.
pub type Run = Rc<dyn Fn(OverviewCommand, &mut Window, &mut App)>;

/// Up to how many checks each has a piece of the bar of its own.
const PIECES: u32 = 24;

const BAR_HEIGHT: f32 = 6.;

/// The room beside a row that I can be at, and that within it: a head, a text and a sign all start after both.
const BESIDE_A_ROW: Pixels = px(12.);
const INSET: Pixels = px(12.);

/// How far one step sets a block in.
const INDENT: f32 = 18.;

/// How wide the shade is at the side that code goes on to.
const SHADE: Pixels = px(28.);

/// How much of its colour a sign keeps that may be out of date.
const FADED: f32 = 0.5;

/// What every part is drawn with.
#[derive(Clone, Copy)]
pub struct Look<'a> {
    pub branch: &'a str,
    pub layout: OverviewLayout,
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
    fn row(&self, id: String, place: Place, also: Option<OverviewCommand>) -> Stateful<Div> {
        let theme = self.theme;
        let is_at = self.is_at(&place);
        let run = Rc::clone(self.run);
        let hover = theme.hover;
        div()
            .id(SharedString::from(id.clone()))
            .debug_selector(move || id)
            .flex()
            .gap(px(12.))
            .px(INSET)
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

/// The row `row` of the overview.
pub fn row(row: Row, look: &Look<'_>) -> AnyElement {
    let theme = look.theme;
    let quiet = |says: String| div().px(INSET).text_color(theme.faint).child(says);
    let said = look.view.said.as_ref().map(|it| &it.said);
    let drawn = match row {
        Row::StackHead => stack(look).map(|it| band(it, look)),
        Row::StackChange(nth) => stacked(nth, look),
        Row::ChecksHead => checks_head(look).map(|it| band(it.px(INSET).py(px(7.)), look)),
        Row::Check(nth) => look.view.open_check(nth).map(|it| {
            let id = format!("overview-check-{nth}");
            div().child(check(id, it, look))
        }),
        Row::PassedCheck(nth) => look.view.passed_check(nth).map(|it| {
            let id = format!("overview-passed-check-{nth}");
            div().child(check(id, it, look))
        }),
        Row::Passed => Some(div().children(passed(look))),
        Row::WhyNothing => look.view.notice.as_ref().map(|it| {
            let (line, under) = words::notice(it, look.stream);
            div()
                .px(INSET)
                .py(px(16.))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(line))
                .child(div().text_color(theme.muted).child(under))
        }),
        Row::DescriptionHead => {
            let id = "overview-description".to_owned();
            let head = look.row(id, Place::Description, None);
            Some(band(head.child(heading("Description")), look))
        }
        Row::Description(nth) => said
            .and_then(|it| it.description.blocks().get(nth))
            .map(|it| {
                let id = format!("overview-description-{nth}");
                let gap = px(5.);
                div().px(INSET).py(gap).child(block(&id, it, look))
            }),
        Row::DescriptionGoesOn => said
            .and_then(|it| words::cut(it.description.shown))
            .map(|says| quiet(says.to_owned())),
        Row::TimelineHead => {
            let head = heading("Timeline").px(INSET).py(px(7.));
            Some(band(head, look))
        }
        Row::Entry(nth) => said
            .and_then(|it| it.entries.get(nth))
            .map(|it| entry(format!("overview-entry-{nth}"), it, look)),
        Row::LeftOut => said
            .and_then(|it| words::left_out(it.entries_left_out))
            .map(quiet),
        Row::Opened => said.map(|it| entry("overview-opened".to_owned(), &it.opened, look)),
    };
    // A band goes from one side to the other, and has its own room.
    let is_band = matches!(
        row,
        Row::StackHead | Row::ChecksHead | Row::DescriptionHead | Row::TimelineHead
    );
    let within = div().w_full().children(drawn);
    match is_band {
        true => within.into_any_element(),
        false => within.px(BESIDE_A_ROW).into_any_element(),
    }
}

/// The head of a part over the whole width. On the page there is room around it instead.
fn band(head: impl IntoElement, look: &Look<'_>) -> Div {
    let theme = look.theme;
    let band = div().px(BESIDE_A_ROW).py(px(3.)).child(head);
    match look.layout {
        // The room is within the row: a list does not count the margins of one.
        OverviewLayout::OverTheCode => div().py(px(6.)).child(
            band.bg(theme.panel_2)
                .border_t_1()
                .border_b_1()
                .border_color(theme.line),
        ),
        OverviewLayout::InPlaceOfTheCode => band.pt(px(16.)),
    }
}

/// What names the pull request, and when its forge said the rest. `checks` stand under its title, and `hides` at its end.
pub fn head(look: &Look<'_>, checks: Option<Div>, hides: impl IntoElement) -> Div {
    let theme = look.theme;
    let quiet = |says: String| div().text_color(theme.muted).child(says);
    let when = look.view.said.as_ref().map(|said| {
        let colour = match said.age {
            Age::Current => theme.faint,
            Age::Old => theme.orange,
        };
        let says = words::read(said.at, look.now);
        let is_asked = look.view.notice == Some(Notice::Reading);
        div()
            .flex()
            .flex_none()
            .gap(px(8.))
            .children(is_asked.then(|| quiet(words::ASKED_AGAIN.to_owned())))
            .child(div().text_color(colour).child(says))
    });
    let title = |says: String| {
        div()
            .text_size(px(20.))
            .line_height(px(27.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(says)
    };
    let opened = look.view.said.as_ref().map(|it| &it.said.opened);
    let Some(line) = &look.view.pull_request else {
        return div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(title(look.branch.to_owned()).flex_1().min_w_0())
            .children(when)
            .child(hides);
    };
    let (icon, colour) = pull_request_sign(line.draft, theme);
    let ground = match line.draft {
        true => theme.raised,
        false => theme.green_soft,
    };
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(6.))
                        .px(px(8.))
                        .py(px(2.))
                        .rounded_full()
                        .bg(ground)
                        .text_color(colour)
                        .child(icon.in_colour(colour))
                        .child(words::state(line.draft)),
                )
                .child(quiet(format!("#{}", line.number)).flex_1())
                .children(when)
                .child(hides),
        )
        .child(title(line.title.clone()))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_x(px(12.))
                .child(quiet(words::by_whom(line, opened, look.now)))
                .children(checks),
        )
}

fn pull_request_sign(draft: bool, theme: &Theme) -> (Icon, Hsla) {
    match draft {
        true => (Icon::Draft, theme.muted),
        false => (Icon::PullRequest, theme.green),
    }
}

/// Why there is nothing new of its forge, over everything, with what asks it again.
pub fn notice(look: &Look<'_>) -> Option<Div> {
    let theme = look.theme;
    let why = match look.view.notice.as_ref()? {
        why @ Notice::NotRead(_) => why,
        Notice::NotSaid | Notice::NoPullRequest | Notice::NotTold | Notice::Reading => return None,
    };
    let (line, under) = words::notice(why, look.stream);
    let run = Rc::clone(look.run);
    let again = div()
        .id("ask-the-forge-again")
        .debug_selector(|| "ask-the-forge-again".to_owned())
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.))
        .cursor_pointer()
        .text_color(theme.muted)
        .hover(|it| it.text_color(theme.text))
        .on_click(move |_, window, cx| run(OverviewCommand::AskAgain, window, cx))
        .child(words::ASK_AGAIN)
        .child(kbd("⌘R", theme));
    Some(
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(24.))
            .py(px(10.))
            .bg(theme.orange_soft)
            .border_b_1()
            .border_color(theme.line)
            .child(div().flex_none().child(Icon::Alert.in_colour(theme.orange)))
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(line),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(theme.muted)
                    .child(under),
            )
            .child(again),
    )
}

/// The head of a part: its name, and what stands next to it.
fn heading(name: &'static str) -> Div {
    div().flex().items_center().gap(px(10.)).child(
        div()
            .flex_none()
            .font_weight(FontWeight::SEMIBOLD)
            .child(name),
    )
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
    Some(
        look.row("overview-stack".to_owned(), Place::Stack, None)
            .child(head),
    )
}

/// The change at `nth` of its stack, from the trunk up.
fn stacked(nth: usize, look: &Look<'_>) -> Option<Div> {
    let changes = &look.view.stack.as_ref()?.changes;
    let line = changes.get(nth)?;
    let theme = look.theme;
    let pull_request = line.change.pull_request.as_ref();
    let (icon, colour) = pull_request.map_or((Icon::Branch, theme.muted), |it| {
        pull_request_sign(it.draft, theme)
    });
    let title = pull_request.map_or(&line.change.branch, |it| &it.title);
    // Of checks that the forge did not say there is no sign, and the one of no checks would say something else.
    let checks = pull_request.and_then(|it| it.checks);
    let checks = checks.map(|it| checks_sign(it, theme));
    let number = pull_request.map(|it| format!("#{}", it.number));
    let is_here = line.is == InStack::Here;
    // Between two signs, at their middle.
    let joins = || {
        div()
            .absolute()
            .left(INSET + px(7.))
            .w(px(1.))
            .h(px(6.))
            .bg(theme.line_2)
    };
    let id = format!("overview-stack-{nth}");
    let row = match line.place() {
        Some(place) => look.row(id, place, Some(OverviewCommand::Open)),
        None => div()
            .id(id)
            .flex()
            .gap(px(12.))
            .px(INSET)
            .py(px(7.))
            .rounded(px(7.)),
    };
    let sign = checks.map(|(icon, colour)| {
        let sign = icon.in_colour(look.sign(colour));
        div()
            .flex_none()
            .debug_selector(move || format!("overview-stack-{nth}-checks"))
            .child(sign)
    });
    let row = row
        .relative()
        .children((nth > 0).then(|| joins().top_0()))
        .children((nth + 1 < changes.len()).then(|| joins().bottom_0()))
        .items_center()
        .when(is_here, |it| it.bg(theme.raised))
        .child(icon.in_colour(look.sign(colour)))
        .children(number.map(|it| div().flex_none().text_color(theme.muted).child(it)))
        .child(div().flex_1().min_w_0().truncate().child(title.clone()))
        .children(
            words::in_stack(line.is, look.layout)
                .map(|says| div().flex_none().text_color(theme.accent_text).child(says)),
        )
        .children(sign);
    Some(div().child(row))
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

/// How many of the checks stand how: `2 failed`, `of 8`.
fn counted(checks: &ChecksSaid, look: &Look<'_>) -> impl Iterator<Item = Div> {
    let theme = look.theme;
    words::checks(checks).into_iter().map(|(state, says)| {
        let colour = match state {
            Some(CheckState::Failed) => look.sign(theme.red),
            Some(CheckState::Running) => look.sign(theme.orange),
            Some(CheckState::Passed) | None => theme.muted,
        };
        div().flex_none().text_color(colour).child(says)
    })
}

/// The checks where they stand far from the head: how many of them stand how.
fn checks_in_short(look: &Look<'_>) -> Option<Div> {
    let checks = &look.view.said.as_ref()?.said.checks;
    let line = div()
        .debug_selector(|| "overview-checks-in-short".to_owned())
        .flex()
        .gap(px(6.));
    Some(line.child("Checks").children(counted(checks, look)))
}

/// The head of the checks: how many of them stand how, and a bar of them.
pub fn checks_head(look: &Look<'_>) -> Option<Div> {
    let theme = look.theme;
    let said = look.view.said.as_ref()?;
    let parts = counted(&said.said.checks, look);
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
            let each = |(count, colour)| (0..count).map(move |_| piece(colour).flex_1().min_w_0());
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
    // Where the head has less room than that, the pieces share what there is.
    let bar = div()
        .debug_selector(|| "overview-checks-bar".to_owned())
        .flex()
        .min_w_0()
        .overflow_hidden()
        .gap(px(2.))
        .w(px(140.))
        .h(px(BAR_HEIGHT));
    Some(bar.children(pieces))
}

/// The line of the checks that passed.
fn passed(look: &Look<'_>) -> Option<Stateful<Div>> {
    let theme = look.theme;
    let said = look.view.said.as_ref()?;
    let ChecksSaid::Known { passed, .. } = &said.said.checks else {
        return None;
    };
    let arrow = match said.passed {
        Passed::Counted => Icon::Chevron,
        Passed::Listed => Icon::ChevronDown,
    };
    let toggle = Some(OverviewCommand::TogglePassed);
    Some(
        look.row("overview-passed".to_owned(), Place::Passed, toggle)
            .cursor_pointer()
            .text_color(theme.muted)
            .child(arrow.in_colour(theme.muted))
            .child(words::passed(passed.len())),
    )
}

fn check(id: String, line: &CheckLine, look: &Look<'_>) -> Stateful<Div> {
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
    look.row(id, line.place(), opens)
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

/// Something that happened, with what somebody wrote under it.
fn entry(id: String, entry: &Entry, look: &Look<'_>) -> Div {
    let theme = look.theme;
    let (icon, colour) = sign_of(&entry.what, theme);
    let line = div()
        .flex()
        .gap(px(6.))
        .child(
            div()
                .flex_none()
                .font_weight(FontWeight::SEMIBOLD)
                .child(words::who(entry, look.view.me()).to_owned()),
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
    let wrote = writing(&id, entry, look);
    let row = look
        .row(id, Place::Entry(entry.id.clone()), None)
        .items_start();
    let within = || div().flex().flex_col().flex_1().min_w_0();
    let row = match look.layout {
        OverviewLayout::OverTheCode => row
            .child(div().flex_none().pt(px(2.)).child(icon.in_colour(colour)))
            .child(within().gap(px(4.)).child(line).children(wrote)),
        // Signs on one line, and a box around what somebody wrote.
        OverviewLayout::InPlaceOfTheCode => {
            let joins = div()
                .absolute()
                .left(px(25.))
                .top_0()
                .bottom_0()
                .w(px(1.))
                .bg(theme.line_2);
            let sign = div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(28.))
                .rounded_full()
                .bg(theme.panel_2)
                .child(icon.in_colour(colour));
            let says = match wrote.is_empty() {
                true => within().pt(px(4.)).child(line),
                false => within()
                    .rounded(px(7.))
                    .border_1()
                    .border_color(theme.line_2)
                    .bg(theme.panel)
                    .child(
                        line.px(px(12.))
                            .py(px(7.))
                            .border_b_1()
                            .border_color(theme.line_2),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .px(px(12.))
                            .py(px(10.))
                            .children(wrote),
                    ),
            };
            row.relative().child(joins).child(sign).child(says)
        }
    };
    div().child(row)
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

/// What somebody wrote with `entry`, one block on each row, and that there is more of it when that is only its beginning.
/// `id` names it among the others in the window.
fn writing(id: &str, entry: &Entry, look: &Look<'_>) -> Vec<AnyElement> {
    let (blocks, shown) = entry.text.beginning();
    let blocks = blocks.iter().enumerate();
    let mut rows: Vec<AnyElement> = blocks
        .map(|(at, it)| block(&format!("{id}-{at}"), it, look).into_any_element())
        .collect();
    rows.extend(words::cut(shown).map(|says| {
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
        // Its lines are never broken: what is wider than its room is scrolled to.
        What::Code(code) => {
            // It stands out from what is behind it: the sheet over the code, or the page.
            let ground = match look.layout {
                OverviewLayout::OverTheCode => theme.raised,
                OverviewLayout::InPlaceOfTheCode => theme.panel_2,
            };
            let (box_of, lines_of) = (id.to_owned(), id.to_owned());
            let lines = div()
                .relative()
                .flex_none()
                .whitespace_nowrap()
                .debug_selector(move || format!("{lines_of}-lines"))
                .child(code.as_str().to_owned())
                .child(fades_where_it_goes_on(ground));
            let scrolls = div()
                .id(SharedString::from(format!("{id}-code")))
                .debug_selector(move || format!("{box_of}-code"))
                .flex()
                .w_full()
                .overflow_x_scroll()
                .restrict_scroll_to_axis()
                .p(px(10.))
                .rounded(px(7.))
                .bg(ground)
                .font_family(theme.mono.clone())
                .text_size(theme.code_size)
                .text_color(theme.text_2)
                .child(lines);
            div().child(scrolls)
        }
        What::Columns(cells) => cells_of(id, cells, FontWeight::SEMIBOLD, colour, look),
        What::Row(cells) => cells_of(id, cells, FontWeight::NORMAL, colour, look),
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

/// A shade at the side of a box that what is in it goes on to. It is as large as what is in the box, and `ground` is the
/// colour of the box.
fn fades_where_it_goes_on(ground: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |lines, (), window, _| {
            let room = window.content_mask().bounds;
            let sides = Sides::of(lines.left()..lines.right(), room.left()..room.right());
            let shaded = |left, angle| {
                let at = point(left, lines.top());
                let from = linear_color_stop(ground, 0.);
                let to = linear_color_stop(ground.opacity(0.), 1.);
                let wide = size(SHADE, lines.size.height);
                fill(Bounds::new(at, wide), linear_gradient(angle, from, to))
            };
            if sides.left {
                window.paint_quad(shaded(room.left(), 90.));
            }
            if sides.right {
                window.paint_quad(shaded(room.right() - SHADE, 270.));
            }
        },
    )
    .absolute()
    .inset_0()
}

/// The sides at which lines go on out of their box.
#[derive(Debug, PartialEq, Eq)]
struct Sides {
    left: bool,
    right: bool,
}

impl Sides {
    fn of(lines: Range<Pixels>, room: Range<Pixels>) -> Self {
        Self {
            left: lines.start < room.start,
            right: lines.end > room.end,
        }
    }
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
fn cells_of(
    id: &str,
    cells: &[Vec<Span>],
    weight: FontWeight,
    colour: Hsla,
    look: &Look<'_>,
) -> Div {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_goes_on_at_the_sides_that_it_is_scrolled_from_or_too_wide_for() {
        let room = px(10.)..px(110.);
        let of = |start, end| {
            let sides = Sides::of(px(start)..px(end), room.clone());
            (sides.left, sides.right)
        };
        assert_eq!(of(20., 100.), (false, false));
        assert_eq!(of(20., 300.), (false, true));
        assert_eq!(of(-50., 200.), (true, true));
        assert_eq!(of(-180., 100.), (true, false));
    }
}
