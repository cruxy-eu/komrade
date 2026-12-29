//! The open safehouse: its head, and its messages, of which only those in sight are drawn.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, Bounds, Div, Entity, FocusHandle, FontWeight, ListAlignment, ListOffset, ListState,
    Pixels, canvas, div, list, prelude::*, px, relative,
};
use gpui_component::input::TextareaState;
use komrade_hq_shell::Attention;
use komrade_hq_theme::{Icon, Theme};
use komrade_kernel::{Address, MessageId, SafehouseId};
use komrade_walkie_talkie_api::{KeptMessage, MailText, Message, Opener, Writer};

use super::{Around, MailPane, Run, address, chip, kind, on_one_line, reply, waits};
use crate::answering::Brings;
use crate::reading;
use crate::state::MailCommand;
use crate::view::{Contact, OpenView, OpensAt, Over, ReplyAt, ReplyView};
use crate::words;

/// How much is measured beyond what is in sight.
const OVERDRAW: f32 = 400.;

/// How the messages of the open safehouse are scrolled.
pub(super) struct Messages {
    state: ListState,
    drawn: Rc<RefCell<Option<Drawn>>>,
}

/// What the list was last made of.
struct Drawn {
    safehouse: SafehouseId,
    /// Which opening of it.
    opened: Option<u64>,
    messages: Arc<Vec<KeptMessage>>,
    /// Whether it was scrolled to where the safehouse opens.
    is_placed: bool,
    /// Where they went on to last.
    goes_on_at: Option<usize>,
    /// What the state was told last to be on the screen, since I look at the window.
    told: Option<OnTheScreen>,
    window: Attention,
    writes: Option<Writes>,
    /// The message that a key asked for last.
    brings: Option<Brings>,
    /// The message that is scrolled to: the one that I write to, or that a key asked for.
    reveals: Option<Reveals>,
}

/// A message that comes on the screen whole.
#[derive(Debug, Clone, Copy)]
struct Reveals {
    /// Its place.
    at: usize,
    /// How many frames may still scroll to it.
    within: u8,
}

/// What of the messages is on the screen, by their positions.
#[derive(Debug, Clone, PartialEq, Eq)]
struct OnTheScreen {
    up_to: Option<u64>,
    whole: BTreeSet<u64>,
}

/// The field that I write in, as it was drawn last.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Writes {
    /// The place of its message.
    at: usize,
    words: MailText,
}

/// The place of a message that is not measured yet is known after a frame, and its height after another one.
const REVEALS_WITHIN: u8 = 3;

/// Whether the message at `bounds` is in `viewport` to its end, and from its beginning when there is room for all of it.
fn is_whole(bounds: Bounds<Pixels>, viewport: Bounds<Pixels>) -> bool {
    let of = |it: Bounds<Pixels>| it.top().into()..it.bottom().into();
    reading::is_whole(of(bounds), of(viewport), 1.)
}

impl Messages {
    pub(super) fn new() -> Self {
        Self {
            state: ListState::new(0, ListAlignment::Top, px(OVERDRAW)),
            drawn: Rc::default(),
        }
    }

    pub(super) fn open(
        &self,
        open: &OpenView,
        me: Option<&Address>,
        pane: &MailPane,
        around: Around,
        theme: &Theme,
        run: &Run,
    ) -> Div {
        self.take_in(open, &pane.reply_keys);
        let drawing = Drawing {
            messages: Arc::clone(&open.messages),
            subject: open.subject.clone(),
            waits: open.waits.clone(),
            over: open.over.clone(),
            replies: open.replies.clone(),
            field: pane.reply.clone(),
            run: Rc::clone(run),
            me: me.cloned(),
            around,
            theme: theme.clone(),
        };
        // Its message is on its way again, and the keys stay in it.
        let without_its_card = open.replies.iter().find(|reply| {
            let mut messages = open.messages.iter().filter_map(|it| it.message.as_ref());
            reply.is_at == ReplyAt::Field && !messages.any(|it| it.id == reply.message)
        });
        let trouble = match &open.contact {
            Contact::Live | Contact::Connecting => None,
            Contact::Lost { reason } => Some(format!("This may not be current: {reason}")),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(head(open, me, theme))
            .children(trouble.map(|says| {
                div()
                    .flex_none()
                    .px(px(22.))
                    .py(px(8.))
                    .border_b_1()
                    .border_color(theme.line)
                    .bg(theme.orange_soft)
                    .text_size(theme.small_size)
                    .text_color(theme.orange)
                    .child(says)
            }))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .child(
                        list(self.state.clone(), move |at, _, _| drawing.message(at)).size_full(),
                    )
                    // It is drawn after the messages, so they are where they are on the screen.
                    .child(self.what_is_seen(run)),
            )
            .children(without_its_card.map(|reply| {
                let field = reply::field(reply, &pane.reply, theme, run);
                div().flex_none().px(px(22.)).pb(px(14.)).child(field)
            }))
    }

    /// Makes the list one of the messages of `open`. It stays where I scrolled it while others come, unless the state has it
    /// go on to those.
    fn take_in(&self, open: &OpenView, reply_keys: &FocusHandle) {
        let mut drawn = self.drawn.borrow_mut();
        let goes_on = drawn.as_ref().is_some_and(|drawn| {
            let before = drawn.messages.iter().map(|it| it.position);
            let now = open.messages.iter().map(|it| it.position);
            let is_it = drawn.safehouse == open.id && drawn.opened == open.opened;
            is_it && now.take(drawn.messages.len()).eq(before)
        });
        if !goes_on {
            self.state.reset(open.messages.len());
            *drawn = None;
        }
        let drawn = drawn.get_or_insert_with(|| Drawn {
            safehouse: open.id.clone(),
            opened: open.opened,
            messages: Arc::clone(&open.messages),
            is_placed: false,
            goes_on_at: None,
            told: None,
            window: open.window,
            writes: None,
            brings: open.brings.clone(),
            reveals: None,
        });
        let before = drawn.messages.len();
        if before < open.messages.len() {
            self.state
                .splice(before..before, open.messages.len() - before);
        }
        drawn.messages = Arc::clone(&open.messages);
        drawn.window = open.window;
        if open.window == Attention::Behind {
            drawn.told = None;
        }
        if !drawn.is_placed
            && let Some(opens_at) = open.opens_at
        {
            drawn.is_placed = true;
            match opens_at {
                OpensAt::Unread(item_ix) => self.state.scroll_to(ListOffset {
                    item_ix,
                    offset_in_item: px(0.),
                }),
                OpensAt::End => self.state.scroll_to_end(),
            }
        }
        if drawn.is_placed && drawn.goes_on_at != open.goes_on_at {
            drawn.goes_on_at = open.goes_on_at;
            // With less under it than there is room for, the list has its end at the bottom.
            if let Some(item_ix) = open.goes_on_at {
                self.state.scroll_to(ListOffset {
                    item_ix,
                    offset_in_item: px(0.),
                });
            }
        }
        let writes = open.replies.iter().find(|it| it.is_at == ReplyAt::Field);
        let writes = writes.and_then(|reply| {
            let mut messages = open.messages.iter();
            let is_it =
                |it: &KeptMessage| it.message.as_ref().is_some_and(|it| it.id == reply.message);
            Some(Writes {
                at: messages.position(is_it)?,
                words: reply.draft.words.clone(),
            })
        });
        if drawn.writes != writes {
            let place = |writes: &Option<Writes>| writes.as_ref().map(|it| it.at);
            let (before, now) = (place(&drawn.writes), place(&writes));
            if before != now {
                if let Some(at) = before {
                    self.has_the_field(at, None);
                }
                if let Some(at) = now {
                    self.has_the_field(at, Some(reply_keys.clone()));
                }
            }
            drawn.reveals = now.map(|at| Reveals {
                at,
                within: REVEALS_WITHIN,
            });
            drawn.writes = writes;
        }
        if drawn.brings != open.brings {
            drawn.brings.clone_from(&open.brings);
            let brings = open.brings.as_ref();
            let at = brings.and_then(|brings| {
                let is_it = |it: &KeptMessage| {
                    let message = it.message.as_ref();
                    message.is_some_and(|it| it.id == brings.message)
                };
                open.messages.iter().position(is_it)
            });
            if let Some(at) = at {
                drawn.reveals = Some(Reveals {
                    at,
                    within: REVEALS_WITHIN,
                });
            }
        }
    }

    /// Has the list draw the message at `at` for as long as `keys` are in it, also when I scroll it out of sight, because
    /// what I type goes nowhere without its field.
    fn has_the_field(&self, at: usize, keys: Option<FocusHandle>) {
        let top = self.state.logical_scroll_top();
        self.state.splice_focusable(at..at + 1, [keys]);
        self.state.scroll_to(top);
    }

    /// Tells the state each time that other messages are on the screen, once they are where the
    /// safehouse opens.
    fn what_is_seen(&self, run: &Run) -> impl IntoElement + use<> {
        let (state, drawn, run) = (self.state.clone(), Rc::clone(&self.drawn), Rc::clone(run));
        let paint = move |_, (), window: &mut gpui::Window, cx: &mut gpui::App| {
            let mut drawn = drawn.borrow_mut();
            let Some(drawn) = drawn
                .as_mut()
                .filter(|it| it.is_placed && it.window == Attention::InFront)
            else {
                return;
            };
            let viewport = state.viewport_bounds();
            let bottom = viewport.bottom() + px(1.);
            if let Some(reveals) = drawn.reveals.take() {
                let Reveals { at, within } = reveals;
                let is_there = match state.bounds_for_item(at) {
                    Some(bounds) if is_whole(bounds, viewport) => true,
                    Some(bounds) if bounds.bottom() > bottom => {
                        state.scroll_by(bounds.bottom() - bottom + px(1.));
                        false
                    }
                    // Its beginning is above the screen, or with no room for that its end is.
                    Some(bounds) => {
                        let above = (bounds.size.height - viewport.size.height).max(px(0.));
                        state.scroll_to(ListOffset {
                            item_ix: at,
                            offset_in_item: above,
                        });
                        false
                    }
                    None => {
                        state.scroll_to_reveal_item(at);
                        false
                    }
                };
                let within = within.saturating_sub(1);
                if !is_there {
                    drawn.reveals = (within > 0).then_some(Reveals { at, within });
                    window.defer(cx, |window, _| window.refresh());
                    return;
                }
            }
            let from = state.logical_scroll_top().item_ix;
            let below = drawn.messages.iter().enumerate().skip(from);
            let seen = below.take_while(|(at, _)| {
                let bounds = state.bounds_for_item(*at);
                bounds.is_some_and(|it| it.bottom() <= bottom)
            });
            let last = seen.last().map(|(_, message)| message.position);
            // What is above the first one in sight was scrolled past.
            let above = from.checked_sub(1).and_then(|at| drawn.messages.get(at));
            let up_to = last.or(above.map(|it| it.position));
            let below = drawn.messages.iter().enumerate().skip(from);
            let there = below.map_while(|(at, message)| {
                let bounds = state.bounds_for_item(at)?;
                let starts = bounds.top() < viewport.bottom();
                starts.then_some((bounds, message.position))
            });
            let whole = there.filter(|(bounds, _)| is_whole(*bounds, viewport));
            let now = OnTheScreen {
                up_to,
                whole: whole.map(|(_, position)| position).collect(),
            };
            if drawn.told.as_ref() != Some(&now) {
                drawn.told = Some(now.clone());
                let safehouse = drawn.safehouse.clone();
                let run = Rc::clone(&run);
                window.defer(cx, move |window, cx| {
                    let OnTheScreen { up_to, whole } = now;
                    let in_view = MailCommand::InView {
                        safehouse,
                        up_to,
                        whole,
                    };
                    run(in_view, window, cx);
                });
            }
        };
        canvas(|_, _, _| (), paint).absolute().size_full()
    }
}

/// What the safehouse is about, in the words of whoever opened it, and who is in it, that one first.
fn head(open: &OpenView, me: Option<&Address>, theme: &Theme) -> Div {
    let Opener { from, written_by } = &open.opened_by;
    let label = |text: String| {
        div()
            .text_size(theme.small_size)
            .text_color(theme.faint)
            .child(text)
    };
    let of = |who: &Address, icon: Option<Icon>| {
        chip(theme)
            .max_w_full()
            .children(icon.map(|it| it.in_colour(theme.muted).size(px(11.))))
            .child(address(who, me, theme).text_size(px(11.)))
    };
    let others = open.with.iter().filter(|it| *it != from);
    div()
        .flex_none()
        .pt(px(14.))
        .pb(px(12.))
        .px(px(22.))
        .border_b_1()
        .border_color(theme.line)
        .child(
            div()
                .mb(px(7.))
                .text_size(px(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(on_one_line(open.subject.as_str())),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.))
                .child(label("Safehouse of".to_owned()))
                .child(of(from, icon_of(*written_by)))
                .children(others.map(|it| of(it, icon_at(it))))
                .child(label(format!("opened by {from}"))),
        )
}

/// What marks something that a session wrote.
fn icon_of(writer: Writer) -> Option<Icon> {
    match writer {
        Writer::Agent => Some(Icon::Session),
        Writer::User | Writer::Unknown => None,
    }
}

fn icon_at(address: &Address) -> Option<Icon> {
    match address {
        Address::Session { .. } => Some(Icon::Session),
        Address::Workspace { .. } | Address::Name { .. } => None,
    }
}

/// What each message is drawn with, for as long as the frame is there.
struct Drawing {
    messages: Arc<Vec<KeptMessage>>,
    /// That of the safehouse, which its head says.
    subject: MailText,
    waits: Vec<MessageId>,
    over: Vec<(MessageId, Over)>,
    replies: Vec<ReplyView>,
    field: Entity<TextareaState>,
    run: Run,
    me: Option<Address>,
    around: Around,
    theme: Theme,
}

impl Drawing {
    /// The message at `at`, with its day over it when that is another one than the day of the message before it.
    fn message(&self, at: usize) -> AnyElement {
        let Some(kept) = self.messages.get(at) else {
            return div().into_any_element();
        };
        let Around { now, zone, .. } = self.around;
        let day = |kept: &KeptMessage| {
            let message = kept.message.as_ref()?;
            Some(words::day(message.sent_at, now, zone))
        };
        let before = self.messages[..at].iter().rev().find_map(day);
        let day = day(kept).filter(|day| before.as_ref() != Some(day));
        let is_last = at + 1 == self.messages.len();
        div()
            .w_full()
            .px(px(22.))
            .pt(px(if at == 0 { 14. } else { 10. }))
            .when(is_last, |it| it.pb(px(14.)))
            .children(day.map(|day| self.separator(day)))
            .child(match &kept.message {
                Some(message) => self.card(message),
                None => self.unreadable(kept.position),
            })
            .into_any_element()
    }

    fn separator(&self, day: String) -> Div {
        let theme = &self.theme;
        div()
            .mb(px(10.))
            .flex()
            .items_center()
            .gap(px(10.))
            .text_size(px(11.5))
            .text_color(theme.faint)
            .child(day)
            .child(div().flex_1().h(px(1.)).bg(theme.line))
    }

    /// A message that the daemon cannot read, which has a place in the safehouse and nothing else that is known.
    fn unreadable(&self, position: u64) -> Div {
        let theme = &self.theme;
        div()
            .rounded(px(8.))
            .border_1()
            .border_color(theme.red.opacity(0.45))
            .px(px(12.))
            .py(px(9.))
            .text_color(theme.red)
            .child(format!("Message {position} cannot be read."))
    }

    fn card(&self, message: &Message) -> Div {
        let theme = &self.theme;
        let does_wait = self.waits.contains(&message.id);
        let card = div()
            .w_full()
            .rounded(px(8.))
            .border_1()
            .border_color(theme.line_2)
            .bg(theme.panel)
            .when(does_wait, |it| it.border_color(theme.accent.opacity(0.45)))
            .child(self.head(message, does_wait))
            .child(self.body(message));
        // The ring around it is as wide as the gap to the others allows.
        match does_wait {
            true => div()
                .mx(px(-3.))
                .p(px(3.))
                .rounded(px(11.))
                .bg(theme.accent_soft)
                .child(card),
            false => card,
        }
    }

    fn head(&self, message: &Message, does_wait: bool) -> Div {
        let theme = &self.theme;
        let me = self.me.as_ref();
        let sent_at = words::time(message.sent_at, self.around.zone);
        let icon = icon_of(message.written_by);
        let since =
            komrade_hq_shell::words::moment(message.sent_at, self.around.now, self.around.zone);
        let kind = kind(message.kind, theme);
        // Who asks has the first line for itself, also in a small window.
        let (beside, below) = match does_wait {
            true => {
                let says = waits(format!("waits for you since {since}"), theme);
                let below = div().flex().flex_wrap().gap(px(8.)).child(kind).child(says);
                (None, Some(below.items_center()))
            }
            false => {
                let over = self.over.iter().find(|(it, _)| *it == message.id);
                let over = over.map(|(_, over)| words::over(*over));
                let over = over.map(|says| chip(theme).text_size(px(11.)).child(says));
                let beside = div()
                    .flex_none()
                    .flex()
                    .gap(px(8.))
                    .child(kind)
                    .children(over);
                (Some(beside), None)
            }
        };
        let has_a_field = self.replies.iter().any(|it| it.message == message.id);
        let begins = message.written_by != Writer::User && !has_a_field;
        let first = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .children(icon.map(|it| it.in_colour(theme.muted).size(px(12.))))
            .child(address(&message.from, me, theme))
            .child(div().flex_none().text_color(theme.faint).child("→"))
            .child(address(&message.to, me, theme))
            .children(beside)
            .child(div().flex_1())
            .children(begins.then(|| reply::begins(message, theme, &self.run)))
            .child(
                div()
                    .flex_none()
                    .text_size(theme.small_size)
                    .text_color(theme.faint)
                    .child(sent_at),
            );
        div()
            .flex()
            .flex_col()
            .gap(px(5.))
            .px(px(12.))
            .py(px(7.))
            .border_b_1()
            .border_color(theme.line)
            .text_size(px(12.5))
            .whitespace_nowrap()
            .child(first)
            .children(below)
    }

    fn body(&self, message: &Message) -> Div {
        let theme = &self.theme;
        let reply = self.replies.iter().find(|it| it.message == message.id);
        let text = message.body.as_str();
        let subject = words::subject_over(message, &self.subject);
        let asks = message.asks.as_ref();
        let has_options = asks.is_some_and(|it| !it.options.is_empty());
        div()
            .pt(px(9.))
            .pb(px(10.))
            .px(px(12.))
            .text_color(theme.text_2)
            .line_height(relative(1.5))
            .children(subject.map(|says| {
                div()
                    .mb(px(4.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text)
                    .child(on_one_line(says))
            }))
            .children((!text.is_empty()).then(|| text.to_owned()))
            .children(message.cut.map(|cut| {
                div()
                    .mt(px(6.))
                    .text_size(theme.small_size)
                    .text_color(theme.orange)
                    .child(format!(
                        "Only its beginning is here. It has {} characters.",
                        cut.of
                    ))
            }))
            .children(has_options.then(|| reply::options(message, reply, theme, &self.run)))
            .children(reply.map(|reply| reply::field(reply, &self.field, theme, &self.run)))
    }
}
