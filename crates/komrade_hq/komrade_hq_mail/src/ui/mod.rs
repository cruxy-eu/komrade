//! The view of the mail, drawn with gpui: the list of safehouses, and the one that is open next to it.
//!
//! It draws what [`MailView`] shows and decides nothing: a click and a key run a command of the mail, through the [`Run`]
//! that the app hands in, and so does what came on the screen of the open safehouse.

mod list;
mod open;
mod reply;

use std::rc::Rc;

use chrono::FixedOffset;
use gpui::{
    AnyElement, App, AppContext, Div, Entity, FocusHandle, Focusable, FontWeight, IntoElement,
    ScrollHandle, SharedString, Window, div, prelude::*, px, relative,
};
use gpui_component::input::{InputEvent, InputState, TextareaState};
use komrade_hq_shell::{Connection, Focus, Timestamp};
use komrade_hq_theme::Theme;
use komrade_hq_theme::bits::{HEAD_HEIGHT, nothing};
use komrade_kernel::Address;
use komrade_walkie_talkie_api::{Kind, MailText};

use crate::state::MailCommand;
use crate::view::MailView;
use crate::words;

use open::Messages;

/// What a click or a key of the view does: it runs a command of the mail.
pub type Run = Rc<dyn Fn(MailCommand, &mut Window, &mut App)>;

/// The width of the list of the mockup. In a small window it has half of the room at most.
const LIST_WIDTH: f32 = 360.;

/// How many lines the field of a reply grows to before it scrolls.
const MOST_LINES: usize = 8;

/// What the view is told that the mail does not hold.
#[derive(Debug, Clone, Copy)]
pub struct Around {
    /// How the stream of my mailbox stands, and when it was last known to be live.
    pub connection: Connection,
    pub as_of: Option<Timestamp>,
    pub focus: Focus,
    pub now: Timestamp,
    /// The zone in which the window writes a moment.
    pub zone: FixedOffset,
}

/// What the view of the mail holds between two frames: its fields, and how far its list and its messages are
/// scrolled.
pub struct MailPane {
    search: Entity<InputState>,
    /// The one field of the replies, which is in the card of the message that I write to.
    reply: Entity<TextareaState>,
    /// What has the keys while they are in that field.
    reply_keys: FocusHandle,
    rows: ScrollHandle,
    messages: Messages,
}

impl MailPane {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        let reply = cx.new(|cx| {
            let field = TextareaState::new(window, cx);
            field.auto_grow(1, MOST_LINES).submit_on_enter(true)
        });
        Self {
            reply_keys: reply.focus_handle(cx),
            reply,
            search: cx.new(|cx| InputState::new(window, cx).placeholder("Search the mail")),
            rows: ScrollHandle::new(),
            messages: Messages::new(),
        }
    }

    /// The search field. What happens to it is told to whoever subscribes, and [`MailPane::command_of`] says what that
    /// means.
    pub fn field(&self) -> &Entity<InputState> {
        &self.search
    }

    /// The field of the replies, as [`field`](Self::field) is that of the search.
    pub fn reply_field(&self) -> &Entity<TextareaState> {
        &self.reply
    }

    /// The command that something that happened to the field of the replies runs, while the mail shows `view`.
    pub fn command_of_the_reply(
        &self,
        event: &InputEvent,
        view: &MailView,
        window: &Window,
        cx: &App,
    ) -> Option<MailCommand> {
        let reply = view.writes()?;
        match event {
            InputEvent::Change => {
                let words = self.reply.read(cx).value();
                let is_new = words.as_ref() != reply.draft.words.as_str();
                let words = MailText::new(words.to_string());
                is_new.then_some(MailCommand::Write { words })
            }
            // Behind another window I am where I was.
            InputEvent::Blur => window.is_window_active().then_some(MailCommand::LeaveReply),
            InputEvent::Focus | InputEvent::PressEnter { .. } => None,
        }
    }

    /// The command that something that happened to the search field runs, while the mail shows `view` and the keys are at
    /// `focus`.
    pub fn command_of(
        &self,
        event: &InputEvent,
        view: &MailView,
        focus: Focus,
        cx: &App,
    ) -> Option<MailCommand> {
        let held = view.list.as_ref()?.search.as_deref();
        match (event, focus) {
            (InputEvent::Change, _) => {
                let query = self.search.read(cx).value().to_string();
                (held.unwrap_or_default() != query).then_some(MailCommand::Search { query })
            }
            (InputEvent::Focus, Focus::Commands | Focus::Tab) => Some(MailCommand::OpenSearch),
            (InputEvent::Focus, Focus::TextInPlace) if view.writes().is_some() => {
                Some(MailCommand::OpenSearch)
            }
            (InputEvent::Blur, Focus::TextInPlace) if view.writes().is_none() => {
                Some(MailCommand::KeepSearch)
            }
            (InputEvent::Focus | InputEvent::Blur | InputEvent::PressEnter { .. }, _) => None,
        }
    }

    /// Whether the field that I am at in `view` has the keys: that of the reply that I write, or that of the search.
    pub fn has_the_keys(&self, view: &MailView, window: &Window, cx: &App) -> bool {
        match view.writes() {
            Some(_) => self.reply_keys.is_focused(window),
            None => self.search.focus_handle(cx).is_focused(window),
        }
    }

    /// Puts the keys in that field.
    pub fn take_the_keys(&self, view: &MailView, window: &mut Window, cx: &mut App) {
        match view.writes() {
            Some(_) => self.reply.update(cx, |reply, cx| reply.focus(window, cx)),
            None => self
                .search
                .update(cx, |search, cx| search.focus(window, cx)),
        }
    }

    /// Puts the words of the search of `view` in its field, and those of the reply that I write in the other one.
    pub fn show(&self, view: &MailView, window: &mut Window, cx: &mut App) {
        let list = view.list.as_ref();
        let query = list.and_then(|it| it.search.as_deref());
        let query = query.unwrap_or_default();
        if self.search.read(cx).value().as_ref() != query {
            let query = query.to_owned();
            self.search
                .update(cx, |search, cx| search.set_value(query, window, cx));
        }
        if let Some(writes) = view.writes() {
            let words = writes.draft.words.as_str().to_owned();
            let invites = words::invites(writes);
            self.reply.update(cx, |reply, cx| {
                if reply.value().as_ref() != words {
                    reply.set_value(words, window, cx);
                }
                reply.set_placeholder(invites, window, cx);
            });
        }
    }

    /// Scrolls the list as little as it takes to have the selected safehouse in sight.
    pub fn show_the_selected(&self, view: &MailView) {
        let list = view.list.as_ref();
        let selected = list.and_then(|it| it.rows.iter().position(|row| row.is_selected));
        if let Some(selected) = selected {
            self.rows.scroll_to_item(selected);
        }
    }

    /// The place, with `before` at the left of its head.
    pub fn place(
        &self,
        before: Option<AnyElement>,
        view: &MailView,
        around: Around,
        theme: &Theme,
        run: &Run,
    ) -> impl IntoElement + use<> {
        let open = match &view.open {
            Some(open) => self
                .messages
                .open(open, view.me.as_ref(), self, around, theme, run),
            None => div()
                .size_full()
                .child(div().h(px(HEAD_HEIGHT)))
                .child(nothing("No safehouse is open", "", theme).size_full()),
        };
        div()
            .size_full()
            .flex()
            .children(view.list.as_ref().map(|list| {
                div()
                    .w(px(LIST_WIDTH))
                    .max_w(relative(0.5))
                    .h_full()
                    .flex_none()
                    .border_r_1()
                    .border_color(theme.line)
                    .child(list::list(self, before, list, around, theme, run))
            }))
            .child(div().flex_1().min_w_0().h_full().child(open))
    }
}

/// A small label with a border.
fn chip(theme: &Theme) -> Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(5.))
        .px(px(8.))
        .py(px(1.))
        .rounded(px(6.))
        .border_1()
        .border_color(theme.line_2)
        .whitespace_nowrap()
        .text_size(theme.small_size)
        .text_color(theme.text_2)
}

/// That something waits for me, in the colour that it has in the list of the workspaces.
fn waits(says: impl Into<SharedString>, theme: &Theme) -> Div {
    chip(theme)
        .px(px(6.))
        .py(px(0.))
        .border_color(theme.accent.opacity(0.5))
        .bg(theme.accent_soft)
        .text_size(px(11.))
        .text_color(theme.accent_text)
        .child(says.into())
}

/// The type of a message.
fn kind(kind: Kind, theme: &Theme) -> Div {
    let (soft, colour) = match kind {
        Kind::Note | Kind::TakenBack | Kind::WentOn | Kind::Unknown => (theme.raised, theme.text_2),
        Kind::Question => (theme.purple_soft, theme.purple),
        Kind::Answer => (theme.accent_soft, theme.accent_text),
        Kind::Escalation => (theme.orange_soft, theme.orange),
    };
    div()
        .flex_none()
        .px(px(6.))
        .rounded(px(4.))
        .bg(soft)
        .text_size(px(10.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(colour)
        .child(words::kind(kind))
}

/// An address, mine in another colour. Mine is short, so where there is no room for both of a message, the other one is cut.
fn address(address: &Address, me: Option<&Address>, theme: &Theme) -> Div {
    let is_me = me == Some(address);
    let colour = match is_me {
        true => theme.accent,
        false => theme.text_2,
    };
    div()
        .map(|it| match is_me {
            true => it.flex_none(),
            false => it.min_w_0().truncate(),
        })
        .font_family(theme.mono.clone())
        .text_size(px(12.))
        .text_color(colour)
        .child(address.to_string())
}

/// `text` on one line.
fn on_one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
