//! The view of the Hotline, drawn with gpui: the rows of the place under their headings.
//!
//! It draws what [`HotlineView`] shows and decides nothing: a click runs a command of the Hotline, through the [`Run`]
//! that the app hands in.

use std::rc::Rc;

use chrono::FixedOffset;
use gpui::{
    AnyElement, App, Div, FontWeight, ScrollHandle, SharedString, Stateful, Window, div,
    prelude::*, px,
};
use komrade_hq_shell::{Connection, Names, Timestamp};
use komrade_hq_theme::bits::{HEAD_HEIGHT, kbd, nothing, once};
use komrade_hq_theme::{Icon, Theme};
use komrade_walkie_talkie_api::{Advice, Waiting};

use crate::item::{Closer, Decided, Item, ItemId};
use crate::order::Group;
use crate::state::{HotlineCommand, HotlineView, RowView, Version};
use crate::words;

/// What a click of the view does: it runs a command of the Hotline.
pub type Run = Rc<dyn Fn(HotlineCommand, &mut Window, &mut App)>;

/// How much of a row is left to see once it is over.
const DIMMED: f32 = 0.45;

/// What the view is told that the Hotline does not hold.
#[derive(Debug, Clone, Copy)]
pub struct Around {
    /// How the stream of my mailbox stands, and when it was last known to be live.
    pub connection: Connection,
    pub as_of: Option<Timestamp>,
    pub now: Timestamp,
    /// The zone in which the window writes a moment.
    pub zone: FixedOffset,
}

/// What the view holds between two frames: how far the rows are scrolled.
#[derive(Default)]
pub struct HotlinePane {
    rows: ScrollHandle,
}

impl HotlinePane {
    /// Scrolls as little as it takes to have the selected row in sight.
    pub fn show_the_selected(&self, view: &HotlineView) {
        // The headings are children of the list as the rows are.
        let mut child = 0;
        let mut before = None;
        for row in &view.rows {
            if before.replace(row.group) != Some(row.group) {
                child += 1;
            }
            if view.selected.as_ref() == Some(&row.item.id()) {
                self.rows.scroll_to_item(child);
                return;
            }
            child += 1;
        }
    }

    /// The place, with `before` at the left of its head.
    pub fn place(
        &self,
        before: Option<AnyElement>,
        view: &HotlineView,
        around: Around,
        theme: &Theme,
        run: &Run,
    ) -> impl IntoElement + use<> {
        let moment = |at| komrade_hq_shell::words::moment(at, around.now, around.zone);
        let as_of = around.as_of.map(moment);
        let notice = words::notice(around.connection, as_of.as_deref());
        let notices = notice
            .into_iter()
            .chain(view.not_served.map(str::to_owned))
            .map(|says| {
                div()
                    .flex_none()
                    .px(px(14.))
                    .py(px(8.))
                    .border_b_1()
                    .border_color(theme.line)
                    .bg(theme.orange_soft)
                    .text_size(theme.small_size)
                    .text_color(theme.orange)
                    .child(says)
            });
        let is_empty = view.rows.is_empty();
        let silence = view
            .came_since_the_silence
            .map(|came| silence(came, theme, run));
        let room = div()
            .id("hotline")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.rows)
            .px(px(14.))
            .pb(px(30.))
            .children(rows(view, around, theme, run))
            .map(|it| match (is_empty, silence) {
                // Nobody said yet what waits.
                (true, None) => it.child(nothing("Asking what waits for you…", "", theme)),
                (true, Some(silence)) => it.justify_center().child(silence),
                (false, silence) => it.children(silence),
            });
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(head(before, view.waits, theme))
            .children(notices)
            .child(room)
    }
}

fn head(before: Option<AnyElement>, waits: usize, theme: &Theme) -> Div {
    div()
        .h(px(HEAD_HEIGHT))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(8.))
        .pl(px(if before.is_some() { 0. } else { 26. }))
        .pr(px(14.))
        .border_b_1()
        .border_color(theme.line)
        .children(before)
        .child(div().font_weight(FontWeight::SEMIBOLD).child("Hotline"))
        .children((waits > 0).then(|| div().text_color(theme.muted).child(waits.to_string())))
}

/// The rows, each group under its heading, which are children of one list.
fn rows(view: &HotlineView, around: Around, theme: &Theme, run: &Run) -> Vec<AnyElement> {
    let mut before = None;
    let mut children = Vec::new();
    for it in &view.rows {
        if before.replace(it.group) != Some(it.group) {
            let so_many = view.rows.iter().filter(|other| other.group == it.group);
            children.push(heading(it.group, so_many.count(), theme).into_any_element());
        }
        let is_at = view.selected.as_ref() == Some(&it.item.id());
        let row = row(it, is_at, &view.names, around.now, theme, run);
        children.push(row.into_any_element());
    }
    children
}

fn heading(group: Group, so_many: usize, theme: &Theme) -> Div {
    div()
        .flex_none()
        .flex()
        .gap(px(6.))
        .pt(px(14.))
        .pb(px(6.))
        .px(px(12.))
        .text_size(theme.small_size)
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text_2)
                .child(words::group(group)),
        )
        .child(div().text_color(theme.faint).child(so_many.to_string()))
}

fn row(
    row: &RowView,
    is_at: bool,
    names: &Names,
    now: Timestamp,
    theme: &Theme,
    run: &Run,
) -> Stateful<Div> {
    let id = row.item.id();
    // It is named after its question, so a press that began on another one is no click on this one.
    let name = match &id {
        ItemId::Message(message) => format!("question:{message}"),
        ItemId::Session(session) => format!("permission:{session}"),
    };
    let is_open = row.left.is_none();
    let click = match row.item {
        Item::Message(_) | Item::WentOn(_) => HotlineCommand::Open(id),
        // The next key in its terminal may say yes, so a click only goes to the row.
        Item::Permission(_) => HotlineCommand::Select(id),
    };
    let run = Rc::clone(run);
    let hover = theme.hover;
    let question = row.item.question();
    let line = |text: String| div().pl(px(8.)).text_color(theme.text_2).child(text);
    div()
        .id(SharedString::from(name))
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(4.))
        .mb(px(4.))
        .px(px(12.))
        .py(px(10.))
        .rounded(px(10.))
        .border_1()
        .border_color(match is_at && is_open {
            true => theme.accent,
            false => theme.line,
        })
        .map(|it| match is_open {
            true => it
                .cursor_pointer()
                .hover(move |style| style.bg(hover))
                .on_click(once(move |window, cx| run(click.clone(), window, cx))),
            false => it.opacity(DIMMED),
        })
        .child(first_line(row, now, theme))
        .child(second_line(row, names, now, theme))
        .children(question.and_then(words::text).map(line))
        .children(words::more(&row.item).map(|says| {
            line(says.to_owned())
                .text_size(theme.small_size)
                .text_color(theme.faint)
        }))
        .children(went_on(&row.item, theme))
        .children(question.map(|it| options(row, it, theme)))
        .children(closer(row, theme))
}

/// What is asked, and how it stands.
fn first_line(row: &RowView, now: Timestamp, theme: &Theme) -> Div {
    let says = match row.left {
        Some(left) => Some(words::left(left).to_owned()),
        None => words::standing(row.standing, now),
    };
    let is_new = row.version == Version::InPlaceOfAnother;
    div()
        .flex()
        .items_start()
        .gap(px(18.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .child(words::title(&row.item)),
        )
        .children(is_new.then(|| {
            div()
                .flex_none()
                .px(px(6.))
                .rounded(px(4.))
                .bg(theme.accent_soft)
                .text_size(px(11.))
                .text_color(theme.accent_text)
                .child(words::NEW_VERSION)
        }))
        .children(says.map(|says| {
            div()
                .flex_none()
                .text_size(theme.small_size)
                .text_color(theme.muted)
                .child(says)
        }))
}

/// Who asks, since when, and what waits for the answer.
fn second_line(row: &RowView, names: &Names, now: Timestamp, theme: &Theme) -> Div {
    let who = match &row.item {
        Item::Permission(blocked) => words::who_is_blocked(blocked),
        Item::Message(_) | Item::WentOn(_) => {
            let question = row.item.question();
            question.map_or_else(String::new, |it| names.of(&it.from))
        }
    };
    let asks = row.item.question().and_then(|it| it.asks.as_ref());
    let holds_up = asks.and_then(|it| it.holds_up.as_ref());
    div()
        .flex()
        .items_center()
        .gap(px(9.))
        .text_size(px(12.))
        .text_color(theme.muted)
        .child(
            div()
                .flex_none()
                .font_family(theme.mono.clone())
                .text_size(px(11.5))
                .child(who),
        )
        .child(
            div()
                .flex_none()
                .text_color(theme.faint)
                .child(words::waits(row, now)),
        )
        .children(holds_up.map(|what| {
            div()
                .min_w_0()
                .truncate()
                .child(words::holds_up(what.as_str()))
        }))
}

fn went_on(item: &Item, theme: &Theme) -> Option<Div> {
    let Item::WentOn(went_on) = item else {
        return None;
    };
    let says = words::went_on_with(went_on.with.as_str());
    Some(div().pl(px(8.)).text_color(theme.accent_text).child(says))
}

/// The answers of `question`, with what each leads to, and which one is recommended. They are to read: I answer in its
/// safehouse.
fn options(row: &RowView, question: &Waiting, theme: &Theme) -> Div {
    let Some(asks) = question.asks.as_ref().filter(|it| !it.options.is_empty()) else {
        return div();
    };
    let recommended = match &asks.advice {
        Some(Advice::Recommends { answer, why }) => Some((*answer, why.as_str())),
        Some(Advice::NoPreference { .. } | Advice::Unknown) | None => None,
    };
    let took = match &row.item {
        Item::WentOn(went_on) => went_on.took,
        Item::Message(_) | Item::Permission(_) => None,
    };
    let quiet = |says: String| {
        div()
            .pl(px(8.))
            .text_size(theme.small_size)
            .text_color(theme.muted)
            .child(says)
    };
    let option = |(option, number): (&komrade_walkie_talkie_api::Choice, usize)| {
        let why = recommended.filter(|(answer, _)| *answer == number);
        let is_marked = why.is_some() || took == Some(number);
        let leads_to = option.leads_to.as_ref();
        div()
            .flex()
            .items_start()
            .gap(px(9.))
            .px(px(8.))
            .py(px(2.))
            .child(
                kbd(&number.to_string(), theme)
                    .flex_none()
                    .when(is_marked, |it| {
                        it.border_color(theme.accent)
                            .bg(theme.accent_soft)
                            .text_color(theme.accent_text)
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text)
                            .child(option.answer.as_str().to_owned()),
                    )
                    .children(
                        leads_to
                            .map(|it| div().text_color(theme.muted).child(it.as_str().to_owned())),
                    )
                    .children(why.map(|(_, why)| {
                        div()
                            .text_color(theme.accent_text)
                            .child(words::recommended(why))
                    })),
            )
    };
    let nothing = words::recommends_nothing(asks.advice.as_ref());
    // What it went on with says enough.
    let nothing = nothing.filter(|_| matches!(row.item, Item::Message(_)));
    div()
        .flex()
        .flex_col()
        .gap(px(1.))
        .children(asks.options.iter().zip(1..).map(option))
        .children(nothing.map(quiet))
        .children(words::undoing(&row.item).map(|says| quiet(says.to_owned())))
}

/// Why the row takes no answer.
fn closer(row: &RowView, theme: &Theme) -> Option<Div> {
    let Decided::Closer(why) = row.decided else {
        return None;
    };
    if matches!(row.item, Item::WentOn(_)) {
        return None;
    }
    let icon = match why {
        Closer::Permission => Icon::Session,
        Closer::Final
        | Closer::NothingToChooseFrom
        | Closer::Escalation
        | Closer::NotUnderstood => Icon::Alert,
    };
    let key = match row.item {
        Item::Permission(_) => "T",
        Item::Message(_) | Item::WentOn(_) => "↵",
    };
    Some(
        div()
            .pl(px(8.))
            .pt(px(2.))
            .flex()
            .items_center()
            .gap(px(7.))
            .text_size(theme.small_size)
            .text_color(theme.orange)
            .child(icon.in_colour(theme.orange))
            .child(words::closer(why))
            .child(kbd(key, theme)),
    )
}

/// That nothing waits any more, with the way back, or how many came since.
fn silence(came: usize, theme: &Theme, run: &Run) -> Div {
    let run = Rc::clone(run);
    let (title, under, button) = match came {
        0 => (
            words::SILENCE.to_owned(),
            Some(words::NOTHING_WAITS),
            words::GO_BACK,
        ),
        _ => (words::came(came), None, words::show(came)),
    };
    let hover = theme.hover;
    div()
        .flex_none()
        .mt(px(18.))
        .px(px(16.))
        .py(px(14.))
        .flex()
        .items_center()
        .gap(px(14.))
        .rounded(px(10.))
        .bg(theme.panel_2)
        .child(Icon::WalkieTalkie.in_colour(theme.muted).size(px(26.)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child(title),
                )
                .children(under.map(|it| div().text_color(theme.muted).child(it))),
        )
        .child(
            div()
                .id("on-from-the-silence")
                .flex_none()
                .flex()
                .items_center()
                .gap(px(7.))
                .px(px(11.))
                .py(px(4.))
                .rounded(px(7.))
                .border_1()
                .border_color(theme.line_2)
                .cursor_pointer()
                .hover(move |style| style.bg(hover))
                .on_click(once(move |window, cx| {
                    run(HotlineCommand::OpenSelected, window, cx);
                }))
                .child(button)
                .child(kbd("↵", theme)),
        )
}
