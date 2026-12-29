//! The open safehouse: its head, and its messages, of which only those in sight are drawn.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, Bounds, Div, FontWeight, ListAlignment, ListOffset, ListState, Pixels,
    SharedString, Stateful, canvas, div, list, prelude::*, px, relative,
};
use gpui_component::tooltip::Tooltip;
use komrade_hq_shell::{Attention, Names};
use komrade_hq_theme::{Icon, Theme};
use komrade_kernel::{Address, MessageId, SafehouseId};
use komrade_walkie_talkie_api::{KeptMessage, MailText, Message, Opener, Writer};

use super::{Around, MailPane, Run, chip, kind, on_one_line, reply, waits};
use crate::answering::Brings;
use crate::reading;
use crate::state::MailCommand;
use crate::talk::{self, Head, Part, Stands, Talk};
use crate::view::{Contact, OpenView, OpensAt, Over, ReplyAt, ReplyView};
use crate::words;

/// The room at the left and the right of the messages and of the field.
const SIDE: f32 = 22.;

/// How wide a text is at most, so that it reads well in a wide window.
const READS_WELL: f32 = 760.;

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
    /// The place of the message of the reply that I am at.
    replies_to: Option<usize>,
    /// How much room there was for the messages, of which the field takes some as I write.
    room: Option<Pixels>,
    /// The message that a key asked for last.
    brings: Option<Brings>,
    /// The message that is scrolled to: one that a key asked for, or that I reply to when there is less room.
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
        self.take_in(open);
        let now = around.now;
        let drawing = Drawing {
            messages: Arc::clone(&open.messages),
            subject: open.subject.clone(),
            waits: open.waits.clone(),
            waited: open.waited.clone(),
            over: open.over.clone(),
            replies: open.replies.clone(),
            field: open.field.as_ref().map(|it| it.message.clone()),
            marked: open.marked.clone(),
            names: open.names.clone(),
            run: Rc::clone(run),
            me: me.cloned(),
            around,
            theme: theme.clone(),
        };
        let reply = open.field.as_ref();
        let name = reply.map(|it| open.names.of(&it.to)).unwrap_or_default();
        // Its message may be on its way again.
        let about = reply.and_then(|it| talk::message_of(&open.messages, &it.message));
        let title = about.map(talk::title);
        let field = reply::field(reply, &name, title.as_deref(), &pane.reply, now, theme, run);
        let trouble = match &open.contact {
            Contact::Live | Contact::Connecting => None,
            Contact::Lost { reason } => Some(format!("This may not be current: {reason}")),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(head(open, theme))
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
            .child(
                div()
                    .flex_none()
                    .px(px(SIDE))
                    .py(px(12.))
                    .border_t_1()
                    .border_color(theme.line)
                    .child(field.max_w(px(READS_WELL))),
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
            replies_to: None,
            room: None,
            // What was asked for before it was drawn comes on the screen as well.
            brings: None,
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
        let place = |id: &MessageId| {
            let mut messages = open.messages.iter();
            messages.position(|it| it.message.as_ref().is_some_and(|it| it.id == *id))
        };
        let field = open.field.as_ref();
        let replies_to = field.filter(|it| it.is_at != ReplyAt::Elsewhere);
        drawn.replies_to = replies_to.and_then(|it| place(&it.message));
        if drawn.brings != open.brings {
            drawn.brings.clone_from(&open.brings);
            let at = open.brings.as_ref().and_then(|it| place(&it.message));
            if let Some(at) = at {
                drawn.reveals = Some(Reveals {
                    at,
                    within: REVEALS_WITHIN,
                });
            }
        }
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
            let before = drawn.room.replace(viewport.size.height);
            // The field grew over what I reply to, which has to be in sight to be sent to.
            if before.is_some_and(|before| viewport.size.height < before)
                && let Some(at) = drawn.replies_to
                && let Some(message) = drawn.messages.get(at)
                && let Some(told) = &drawn.told
                && told.whole.contains(&message.position)
            {
                drawn.reveals.get_or_insert(Reveals {
                    at,
                    within: REVEALS_WITHIN,
                });
            }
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
fn head(open: &OpenView, theme: &Theme) -> Div {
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
            .child(name(who, &open.names, "with", theme).text_size(px(11.)))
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
                .child(label(format!("opened by {}", open.names.of(from)))),
        )
}

/// What `who` is called, and all of the address when I point at it. `at` tells it from the same name elsewhere.
fn name(who: &Address, names: &Names, at: &str, theme: &Theme) -> Stateful<Div> {
    let all = SharedString::from(who.to_string());
    div()
        .id(SharedString::from(format!("name:{at}:{who}")))
        .min_w_0()
        .truncate()
        .text_color(theme.text)
        .tooltip(move |window, cx| Tooltip::new(all.clone()).build(window, cx))
        .child(names.of(who))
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
    waited: BTreeSet<MessageId>,
    over: Vec<(MessageId, Over)>,
    replies: Vec<ReplyView>,
    /// The message that the field is for.
    field: Option<MessageId>,
    marked: Option<MessageId>,
    names: Names,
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
        let is_last = at + 1 == self.messages.len();
        let row = |over: f32| {
            div()
                .w_full()
                .px(px(SIDE))
                .pt(px(if at == 0 { 14. } else { over }))
                .when(is_last, |it| it.pb(px(14.)))
        };
        let unreadable = || {
            let says = self.unreadable(kept.position).max_w(px(READS_WELL));
            row(14.).child(says).into_any_element()
        };
        let talk = Talk {
            messages: &self.messages,
            names: &self.names,
            me: self.me.as_ref(),
            waited: &self.waited,
            now: self.around.now,
            zone: self.around.zone,
        };
        let Some((message, line)) = kept.message.as_ref().zip(talk.line(at)) else {
            return unreadable();
        };
        let over = match line.head {
            Some(_) => 14.,
            None => 5.,
        };
        row(over)
            .children(line.day.map(|day| self.separator(day)))
            .child(match line.stands {
                Stands::Apart => self.apart(message, line.head.as_ref()),
                Stands::InTheTalk => self.in_the_talk(message, line.head.as_ref()),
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

    fn is_marked(&self, message: &Message) -> bool {
        self.marked.as_ref() == Some(&message.id)
    }

    /// A question to me, in a box. What waits for me has a ring around it, and the one that the field is for a stronger one.
    fn apart(&self, message: &Message, head: Option<&Head>) -> Div {
        let theme = &self.theme;
        let does_wait = self.waits.contains(&message.id);
        let edge = match (self.is_marked(message), does_wait) {
            (true, _) => theme.accent,
            (false, true) => theme.accent.opacity(0.45),
            (false, false) => theme.line_2,
        };
        let when = match does_wait {
            true => {
                let Around { now, zone, .. } = self.around;
                let since = komrade_hq_shell::words::moment(message.sent_at, now, zone);
                waits(format!("waits for you since {since}"), theme)
            }
            false => self.time(message),
        };
        let first = head.map(|head| {
            // In a small window that it waits goes to a line of its own, before a name is cut.
            let says = self.head(message, head).flex_wrap().child(when);
            div()
                .flex()
                .items_start()
                .gap(px(8.))
                .mb(px(4.))
                .child(says.flex_1().min_w_0())
                .child(reply::begins(message, theme, &self.run))
        });
        let of_box = div()
            .w_full()
            .rounded(px(8.))
            .border_1()
            .border_color(edge)
            .bg(theme.panel)
            .px(px(12.))
            .py(px(9.))
            .children(first)
            .child(self.body(message));
        let around = div().max_w(px(READS_WELL));
        match does_wait {
            true => around
                .mx(px(-3.))
                .p(px(3.))
                .rounded(px(11.))
                .bg(theme.accent_soft)
                .child(of_box),
            false => around.child(of_box),
        }
    }

    /// Any other message. What I can do with it shows while I point at it.
    fn in_the_talk(&self, message: &Message, head: Option<&Head>) -> Div {
        let theme = &self.theme;
        let group = SharedString::from(format!("message:{}", message.id));
        let is_mine = message.written_by == Writer::User;
        let time = head.is_none().then(|| self.time(message));
        let begins = (!is_mine).then(|| reply::begins(message, theme, &self.run));
        let pointed_at = div()
            .absolute()
            .top_0()
            .right_0()
            .flex()
            .items_center()
            .gap(px(8.))
            .pl(px(8.))
            .bg(theme.bg)
            .invisible()
            .group_hover(group.clone(), |it| it.visible())
            .children(time)
            .children(begins);
        let mark = self.is_marked(message).then(|| {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(px(-10.))
                .w(px(2.))
                .rounded(px(1.))
                .bg(theme.accent)
        });
        div()
            .group(group)
            .relative()
            .max_w(px(READS_WELL))
            .children(mark)
            .children(head.map(|it| self.head(message, it).child(self.time(message))))
            .children(head.and_then(|it| self.answers(it)))
            .child(self.body(message))
            .child(pointed_at)
    }

    fn time(&self, message: &Message) -> Div {
        let theme = &self.theme;
        div()
            .flex_none()
            .text_size(theme.small_size)
            .text_color(theme.faint)
            .child(words::time(message.sent_at, self.around.zone))
    }

    /// The question that `message` answers, on one line.
    fn answers(&self, head: &Head) -> Option<Div> {
        let theme = &self.theme;
        let question = head.answers.as_ref()?;
        let says = div()
            .mb(px(2.))
            .truncate()
            .text_size(theme.small_size)
            .text_color(theme.muted);
        Some(says.child(words::answers(question)))
    }

    /// Who wrote `message`, to whom and what it is, without when.
    fn head(&self, message: &Message, head: &Head) -> Div {
        let theme = &self.theme;
        let id = &message.id;
        let writer = name(&message.from, &self.names, &format!("from:{id}"), theme);
        let is_mine = message.written_by == Writer::User;
        let writer = writer
            .font_weight(FontWeight::SEMIBOLD)
            .when(is_mine, |it| it.text_color(theme.accent));
        let to = head.to.as_ref().map(|to| {
            let name = name(to, &self.names, &format!("to:{id}"), theme);
            let arrow = div().flex_none().text_color(theme.faint).child("→");
            let to = div().min_w_0().flex().items_center().gap(px(6.));
            to.child(arrow).child(name.text_color(theme.text_2))
        });
        let over = self.over.iter().find(|(it, _)| it == id);
        let over = over.map(|(_, over)| words::over(*over));
        let over = over.map(|says| chip(theme).text_size(px(11.)).child(says));
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .mb(px(2.))
            .whitespace_nowrap()
            .child(writer)
            .children(to)
            .children(head.kind.map(|it| kind(it, theme)))
            .children(over)
    }

    fn body(&self, message: &Message) -> Div {
        let theme = &self.theme;
        let id = &message.id;
        let reply = self.replies.iter().find(|it| it.message == *id);
        let kept = reply.filter(|_| self.field.as_ref() != Some(id));
        let kept = kept.and_then(|it| reply::kept(it, self.around.now, theme, &self.run));
        let subject = words::subject_over(message, &self.subject);
        let asks = message.asks.as_ref();
        let has_options = asks.is_some_and(|it| !it.options.is_empty());
        let colour = match message.written_by {
            Writer::User => theme.accent_text,
            Writer::Agent | Writer::Unknown => theme.text_2,
        };
        let part = |(part, number): (Part<'_>, usize)| match part {
            Part::Text(text) => div().child(text.to_owned()).into_any_element(),
            Part::Code(code) => self.code(format!("code:{id}:{number}"), code),
        };
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .text_color(colour)
            .line_height(relative(1.5))
            .children(subject.map(|says| {
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text)
                    .child(on_one_line(says))
            }))
            .children(
                talk::parts(message.body.as_str())
                    .into_iter()
                    .zip(0..)
                    .map(part),
            )
            .children(message.cut.map(|cut| {
                div()
                    .text_size(theme.small_size)
                    .text_color(theme.orange)
                    .child(format!(
                        "Only its beginning is here. It has {} characters.",
                        cut.of
                    ))
            }))
            .children(has_options.then(|| reply::options(message, reply, theme, &self.run)))
            .children(kept)
    }

    /// A block of code, which scrolls sideways and never wraps.
    fn code(&self, id: String, code: &str) -> AnyElement {
        let theme = &self.theme;
        div()
            .id(SharedString::from(id))
            .w_full()
            .rounded(px(6.))
            .border_1()
            .border_color(theme.line)
            .bg(theme.raised)
            .px(px(10.))
            .py(px(7.))
            .overflow_x_scroll()
            // Up and down is for the messages, also over the code.
            .restrict_scroll_to_axis()
            .font_family(theme.mono.clone())
            .text_size(px(12.))
            .text_color(theme.text)
            .whitespace_nowrap()
            .child(div().flex_none().child(code.to_owned()))
            .into_any_element()
    }
}
