//! What I send to a message: the options of a question in its box, the field under the messages, and what I have for the
//! other ones.

use gpui::{Div, Entity, MouseButton, SharedString, Stateful, Window, div, prelude::*, px};
use gpui_component::input::{Textarea, TextareaState};
use komrade_hq_replies::{Holds, Standing};
use komrade_hq_shell::Timestamp;
use komrade_hq_theme::Theme;
use komrade_hq_theme::bits::{answer, kbd, once};
use komrade_walkie_talkie_api::{Advice, Choice, MailText, Message};

use super::Run;
use crate::answering::ReplyTo;
use crate::state::MailCommand;
use crate::view::{ReplyAt, ReplyIs, ReplyView};
use crate::words;

/// An element that is pressed, and leaves the keys where they are. After the first click another message may be meant, so
/// the second one of a double click does nothing.
fn pressed(id: String, command: MailCommand, run: &Run) -> Stateful<Div> {
    let run = Run::clone(run);
    let click = once(move |window, cx| run(command.clone(), window, cx));
    div()
        .id(SharedString::from(id))
        .on_mouse_down(MouseButton::Left, |_, window: &mut Window, _| {
            window.prevent_default();
        })
        .on_click(click)
}

/// The options of `message`, each of which a click chooses while `reply` answers it.
pub(super) fn options(
    message: &Message,
    reply: Option<&ReplyView>,
    theme: &Theme,
    run: &Run,
) -> Div {
    let answers = reply.filter(|it| it.is == ReplyIs::Answer);
    let chosen = answers.and_then(|it| it.draft.option.as_ref());
    let chosen = chosen.map(|it| it.number);
    let can_choose = answers.is_some_and(|it| !it.draft.is_closed());
    let advice = message.asks.as_ref().and_then(|it| it.advice.as_ref());
    let (recommended, none) = match advice {
        Some(Advice::Recommends { answer, why }) => (Some((*answer, why.as_str())), None),
        Some(Advice::NoPreference { why }) => (None, Some(why.as_str())),
        Some(Advice::Unknown) | None => (None, None),
    };
    let none = none.map(komrade_hq_shell::words::recommends_nothing);
    let option = |(option, number): (&Choice, usize)| {
        let is_chosen = chosen == Some(number);
        let leads_to = option.leads_to.as_ref().map(MailText::as_str);
        let why = recommended.filter(|(answer, _)| *answer == number);
        let why = why.map(|(_, why)| komrade_hq_shell::words::recommended(why));
        let says = answer(option.answer.as_str(), leads_to, why, theme);
        let command = MailCommand::ChooseOptionOf {
            message: message.id.clone(),
            number,
        };
        let row = match can_choose {
            true => pressed(format!("option:{}:{number}", message.id), command, run)
                .cursor_pointer()
                .when(!is_chosen, |it| it.hover(|it| it.bg(theme.hover))),
            false => div().id(SharedString::from(format!(
                "option:{}:{number}",
                message.id
            ))),
        };
        row.flex()
            .items_start()
            .gap(px(10.))
            .px(px(10.))
            .py(px(7.))
            .rounded(px(7.))
            .border_1()
            .border_color(if is_chosen {
                theme.accent
            } else {
                theme.line_2
            })
            .when(is_chosen, |it| it.bg(theme.accent_soft))
            .child(kbd(&number.to_string(), theme).flex_none())
            .child(says)
    };
    let options = message.asks.iter().flat_map(|it| &it.options);
    div()
        .mt(px(9.))
        .flex()
        .flex_col()
        .gap(px(6.))
        .children(options.zip(1..).map(option))
        .children(none.map(|says| {
            div()
                .text_size(theme.small_size)
                .text_color(theme.muted)
                .child(says)
        }))
}

/// The field under the messages with its button, over it what it does, and under it why it was not sent. `reply` is what it
/// is for, to the one at `name`, about `title`, and never one that is on its way.
pub(super) fn field(
    reply: Option<&ReplyView>,
    name: &str,
    title: Option<&str>,
    field: &Entity<TextareaState>,
    now: Timestamp,
    theme: &Theme,
    run: &Run,
) -> Div {
    let Some(reply) = reply else {
        let says = div().text_color(theme.faint).child(words::FOR_NOTHING);
        let nothing = div().id("field:none").px(px(10.)).py(px(6.)).child(says);
        return div().flex().child(edge(nothing, theme));
    };
    let draft = &reply.draft;
    let id = &reply.message;
    let words = draft.words.as_str();
    let holds = match reply.is_at {
        ReplyAt::Field => edge(
            div()
                .id(SharedString::from(format!("field:{id}")))
                .child(Textarea::new(field).appearance(false).bordered(false)),
            theme,
        )
        .border_color(theme.accent),
        ReplyAt::Options | ReplyAt::Elsewhere => {
            let command = MailCommand::Reply(ReplyTo::This(id.clone()));
            let says = match words.trim().is_empty() {
                true => div()
                    .text_color(theme.faint)
                    .truncate()
                    .child(words::invites(reply, name)),
                false => div().text_color(theme.text_2).child(words.to_owned()),
            };
            let box_of = pressed(format!("words:{id}"), command, run).cursor_text();
            let says = box_of.px(px(10.)).py(px(6.)).child(says);
            edge(says.max_h(px(MOST_HEIGHT)).overflow_hidden(), theme)
        }
    };
    let send = MailCommand::SendTo {
        message: id.clone(),
    };
    let button = match draft.is_empty() {
        false => pressed(format!("send:{id}"), send, run).cursor_pointer(),
        true => div()
            .id(SharedString::from(format!("send:{id}")))
            .opacity(0.5),
    };
    let button = button
        .flex_none()
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(10.))
        .py(px(6.))
        .rounded(px(6.))
        .bg(theme.accent)
        .text_color(gpui::white())
        .whitespace_nowrap()
        .child(words::sends(reply.is))
        .child(
            kbd("⏎", theme)
                .bg(gpui::transparent_black())
                .border_color(gpui::white().opacity(0.35))
                .text_color(gpui::white()),
        );
    let says_first = words::note(reply);
    div()
        .child(
            div()
                .mb(px(6.))
                .truncate()
                .text_size(theme.small_size)
                .text_color(theme.text_2)
                .child(words::goes_to(reply, name, title)),
        )
        .child(
            div()
                .flex()
                .items_end()
                .gap(px(8.))
                .child(holds)
                .child(button),
        )
        .children(says_first.map(|says| note(says, theme.muted, theme)))
        .children(became(reply, now, theme, run))
}

/// As high as the field with the most lines that it grows to: each of them, and the room over and under them.
const MOST_HEIGHT: f32 = super::MOST_LINES as f32 * 20. + 12.;

fn edge<E: Styled>(of: E, theme: &Theme) -> E {
    of.flex_1()
        .min_w_0()
        .rounded(px(6.))
        .border_1()
        .border_color(theme.line_2)
        .bg(theme.bg)
}

fn note(says: String, colour: gpui::Hsla, theme: &Theme) -> Div {
    div()
        .mt(px(6.))
        .text_size(theme.small_size)
        .text_color(colour)
        .child(says)
}

/// What became of `reply`, and what I can do with one that was sent or may be.
fn became(reply: &ReplyView, now: Timestamp, theme: &Theme, run: &Run) -> Option<Div> {
    let draft = &reply.draft;
    let id = &reply.message;
    let says = komrade_hq_replies::words::standing(&draft.standing, now)?;
    let colour = match draft.standing {
        Standing::Writing | Standing::Held(Holds::Until(_)) | Standing::Sending => theme.muted,
        Standing::Held(Holds::MailIsAway | Holds::NotKnown) | Standing::MayBeSent { .. } => {
            theme.orange
        }
        Standing::NotSent { .. } | Standing::Damaged { .. } => theme.red,
    };
    let small = |name: &str, says: &'static str, command| {
        pressed(format!("{name}:{id}"), command, run)
            .cursor_pointer()
            .px(px(8.))
            .py(px(2.))
            .rounded(px(6.))
            .border_1()
            .border_color(theme.line_2)
            .text_size(theme.small_size)
            .text_color(theme.text_2)
            .hover(|it| it.bg(theme.hover))
            .child(says)
    };
    let gives_up = draft.can_be_let_go_of().then(|| {
        let copy = MailCommand::CopyReply {
            message: id.clone(),
        };
        let let_go = MailCommand::LetGoOfReply {
            message: id.clone(),
        };
        div()
            .mt(px(6.))
            .flex()
            .gap(px(6.))
            .child(small("copy", words::COPY, copy))
            .child(small("let-go", words::LET_GO, let_go))
    });
    let says = note(says, colour, theme);
    Some(div().child(says).children(gives_up))
}

/// What I have for a message that the field is not for, under that message. A click goes on with it.
pub(super) fn kept(reply: &ReplyView, now: Timestamp, theme: &Theme, run: &Run) -> Option<Div> {
    let draft = &reply.draft;
    if draft.is_empty() {
        return None;
    }
    let id = &reply.message;
    let is_closed = draft.is_closed();
    let command = MailCommand::Reply(ReplyTo::This(id.clone()));
    let words = match is_closed {
        true => div().id(SharedString::from(format!("kept:{id}"))),
        false => pressed(format!("kept:{id}"), command, run).cursor_pointer(),
    };
    let words = words
        .text_color(theme.text_2)
        .child(draft.body().as_str().to_owned());
    let is_begun = draft.standing == Standing::Writing;
    let not_sent = is_begun.then(|| note(words::NOT_SENT_YET.to_owned(), theme.muted, theme));
    Some(
        div()
            .mt(px(8.))
            .pl(px(10.))
            .border_l_2()
            .border_color(theme.line_2)
            .child(words)
            .children(not_sent)
            .children(became(reply, now, theme, run)),
    )
}

/// What begins a reply to `message`.
pub(super) fn begins(message: &Message, theme: &Theme, run: &Run) -> Stateful<Div> {
    let command = MailCommand::Reply(ReplyTo::This(message.id.clone()));
    let hover = theme.text;
    pressed(format!("reply:{}", message.id), command, run)
        .flex_none()
        .cursor_pointer()
        .text_size(theme.small_size)
        .text_color(theme.muted)
        .hover(move |it| it.text_color(hover))
        .child(words::BEGINS)
}
