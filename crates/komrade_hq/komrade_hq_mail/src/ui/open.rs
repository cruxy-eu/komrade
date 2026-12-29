//! The open safehouse: its head, and its messages, of which only those in sight are drawn.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, Div, FontWeight, ListAlignment, ListOffset, ListState, canvas, div, list,
    prelude::*, px, relative,
};
use komrade_hq_shell::Attention;
use komrade_hq_theme::bits::kbd;
use komrade_hq_theme::{Icon, Theme};
use komrade_kernel::{Address, MessageId, SafehouseId};
use komrade_walkie_talkie_api::{Choice, KeptMessage, MailText, Message, Opener, Writer};

use super::{Around, Run, address, chip, kind, on_one_line, waits};
use crate::state::MailCommand;
use crate::view::{Contact, OpenView, OpensAt};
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
    told: Option<Option<u64>>,
    window: Attention,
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
        around: Around,
        theme: &Theme,
        run: &Run,
    ) -> Div {
        self.take_in(open);
        let drawing = Drawing {
            messages: Arc::clone(&open.messages),
            subject: open.subject.clone(),
            waits: open.waits.clone(),
            me: me.cloned(),
            around,
            theme: theme.clone(),
        };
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
    }

    /// Makes the list one of the messages of `open`. It stays where I scrolled it while others come, unless the state has it
    /// go on to those.
    fn take_in(&self, open: &OpenView) {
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
    }

    /// Tells the state each time the end of another message is the last one on the screen, once they are where the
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
            let bottom = state.viewport_bounds().bottom() + px(1.);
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
            if drawn.told != Some(up_to) {
                drawn.told = Some(up_to);
                let safehouse = drawn.safehouse.clone();
                let run = Rc::clone(&run);
                window.defer(cx, move |window, cx| {
                    run(MailCommand::InView { safehouse, up_to }, window, cx);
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
            false => (Some(kind), None),
        };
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
        let options = message.asks.as_ref().map_or(&[][..], |it| &it.options);
        let text = message.body.as_str();
        let subject = words::subject_over(message, &self.subject);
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
            .children((!options.is_empty()).then(|| {
                let option = |(option, number): (&Choice, usize)| {
                    div()
                        .flex()
                        .items_start()
                        .gap(px(10.))
                        .px(px(10.))
                        .py(px(7.))
                        .rounded(px(7.))
                        .border_1()
                        .border_color(theme.line_2)
                        .child(kbd(&number.to_string(), theme).flex_none())
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text)
                                .child(option.answer.as_str().to_owned()),
                        )
                };
                div()
                    .mt(px(9.))
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .children(options.iter().zip(1..).map(option))
            }))
    }
}
