//! The view of the dialog, drawn with gpui.
//!
//! It draws what [`StartView`] shows and decides nothing: a click and a key run a command of the dialog, through the
//! [`Run`] that the app hands in. What lies around the dialog, the dimmed window among it, is the app's.

mod form;
mod menu;

use std::cell::Cell;
use std::rc::Rc;

use chrono::FixedOffset;
use gpui::{
    AnyElement, App, AppContext, Div, Entity, EntityId, FontWeight, Pixels, ScrollHandle,
    SharedString, Window, div, point, prelude::*, px,
};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::tooltip::Tooltip;
use komrade_hq_shell::Timestamp;
use komrade_hq_theme::bits::once;
use komrade_hq_theme::{Icon, Theme};

use crate::state::{Field, StartCommand};
use crate::view::{BesideView, CommandView, FormView, NoProjectView, StartView};

/// The width of the dialog of the mockup.
pub const WIDTH: f32 = 560.;

/// What a click or a key of the view does: it runs a command of the dialog.
pub type Run = Rc<dyn Fn(StartCommand, &mut Window, &mut App)>;

/// When and where the dialog is drawn: a moment that it says is written as I would.
#[derive(Debug, Clone, Copy)]
pub struct Around {
    pub now: Timestamp,
    pub zone: FixedOffset,
}

/// What the view of the dialog holds between two frames: its fields, and how far the open list is scrolled.
pub struct StartPane {
    start_from: Entity<InputState>,
    name: Entity<InputState>,
    branch: Entity<InputState>,
    command: Entity<InputState>,
    search: Entity<InputState>,
    lines: ScrollHandle,
    /// How far the dialog is scrolled, in a window that is too low for it.
    scrolled: ScrollHandle,
    /// The field that had the keys when it was last shown.
    at: Cell<Option<Field>>,
}

impl StartPane {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        let mut field = || cx.new(|cx| InputState::new(window, cx));
        Self {
            start_from: field(),
            name: field(),
            branch: field(),
            command: field(),
            search: field(),
            lines: ScrollHandle::new(),
            scrolled: ScrollHandle::new(),
            at: Cell::new(None),
        }
    }

    /// What the app scrolls the dialog with. It follows the keys.
    pub fn scrolled(&self) -> &ScrollHandle {
        &self.scrolled
    }

    /// Its fields. What happens to one is told to whoever subscribes, and [`StartPane::command_of`] says what that
    /// means.
    pub fn fields(&self) -> [&Entity<InputState>; 5] {
        [
            &self.start_from,
            &self.name,
            &self.branch,
            &self.command,
            &self.search,
        ]
    }

    /// The command that something that happened to the field `of` runs, while the dialog shows `view`.
    pub fn command_of(
        &self,
        of: EntityId,
        event: &InputEvent,
        view: &StartView,
        cx: &App,
    ) -> Option<StartCommand> {
        let StartView::Form(form) = view else {
            return None;
        };
        if of == self.search.entity_id() {
            let query = self.search.read(cx).value().to_string();
            let is_another = form.menu.as_ref().is_some_and(|menu| menu.query != query);
            let changed = matches!(event, InputEvent::Change) && is_another;
            return changed.then_some(StartCommand::Search { query });
        }
        let (field, input, held) = if of == self.start_from.entity_id() {
            (Field::StartFrom, &self.start_from, form.input.as_str())
        } else if of == self.command.entity_id() {
            let shown = command(form)?;
            return match event {
                InputEvent::Change => {
                    let text = self.command.read(cx).value().to_string();
                    (text != shown.command).then_some(StartCommand::TypeCommand { text })
                }
                InputEvent::Focus if !shown.has_the_keys => Some(StartCommand::GoToCommand),
                _ => None,
            };
        } else {
            let advanced = form.advanced.as_ref()?;
            if of == self.name.entity_id() {
                (Field::Name, &self.name, advanced.name.as_str())
            } else {
                (Field::Branch, &self.branch, advanced.branch.as_str())
            }
        };
        match event {
            InputEvent::Change => {
                let text = input.read(cx).value().to_string();
                (text != held).then_some(StartCommand::Type { field, text })
            }
            InputEvent::Focus if form.field != field || form.menu.is_some() => {
                Some(StartCommand::GoTo { field })
            }
            _ => None,
        }
    }

    /// The field that has the keys while the dialog shows `view`, or none when they are at something else of it.
    pub fn field_with_the_keys(&self, view: &StartView) -> Option<&Entity<InputState>> {
        let StartView::Form(form) = view else {
            return None;
        };
        if form.half_way.is_some() {
            return None;
        }
        if form.menu.is_some() {
            return Some(&self.search);
        }
        if form.sessions.is_some() {
            return command(form)
                .filter(|it| it.has_the_keys)
                .map(|_| &self.command);
        }
        match form.field {
            Field::StartFrom => Some(&self.start_from),
            Field::Name => Some(&self.name),
            Field::Branch => Some(&self.branch),
            Field::Project | Field::Base | Field::Session | Field::Advanced => None,
        }
    }

    /// Puts what `view` says in the fields.
    pub fn show(&self, view: &StartView, window: &mut Window, cx: &mut App) {
        let StartView::Form(form) = view else {
            return;
        };
        if self.at.replace(Some(form.field)) != Some(form.field) {
            self.scroll_to(form.field);
        }
        let mut put = |field: &Entity<InputState>, text: &str, asks: &str| {
            let (text, asks) = (text.to_owned(), SharedString::from(asks.to_owned()));
            field.update(cx, |field, cx| {
                field.set_placeholder(asks, window, cx);
                if field.value().as_ref() != text {
                    field.set_value(text, window, cx);
                }
            });
        };
        put(&self.start_from, &form.input, form.takes);
        if let Some(view) = command(form) {
            put(&self.command, &view.command, view.takes);
        }
        if let Some(advanced) = &form.advanced {
            put(&self.name, &advanced.name, &advanced.proposed_name);
            put(&self.branch, &advanced.branch, &advanced.proposed_branch);
        }
        if let Some(menu) = &form.menu {
            put(&self.search, &menu.query, menu.asks);
            if let Some(at) = menu.lines.iter().position(|line| line.is_at) {
                self.lines.scroll_to_item(at);
            }
        }
    }

    /// Has the half of the dialog in sight that `field` is in.
    fn scroll_to(&self, field: Field) {
        match field {
            Field::Project | Field::Base | Field::StartFrom => {
                self.scrolled.set_offset(point(px(0.), px(0.)))
            }
            Field::Session | Field::Advanced | Field::Name | Field::Branch => {
                self.scrolled.scroll_to_bottom();
            }
        }
    }

    /// The dialog, `width` wide.
    pub fn dialog(
        &self,
        view: &StartView,
        around: Around,
        width: Pixels,
        theme: &Theme,
        run: &Run,
    ) -> AnyElement {
        let rest = match view {
            StartView::Reading => said("The projects are being read.", theme),
            StartView::Unavailable { reason } => {
                said("It is not known which projects there are", theme).child(under(reason, theme))
            }
            StartView::NoProject(view) => no_project(view, theme, run),
            StartView::Form(form) => form::form(self, form, around, theme, run),
        };
        let bright = theme.text;
        div()
            .relative()
            .w(width)
            .flex()
            .flex_col()
            .px(px(28.))
            .pt(px(26.))
            .pb(px(22.))
            .bg(theme.slide_over)
            .text_color(theme.text)
            .child(
                div()
                    .mb(px(20.))
                    .text_size(px(17.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("New workspace"),
            )
            .child(
                div()
                    .id("close-dialog")
                    .absolute()
                    .right(px(16.))
                    .top(px(16.))
                    .p(px(5.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(move |style| style.bg(gpui::white().opacity(0.06)).text_color(bright))
                    .tooltip(|window, cx| Tooltip::new("Close  esc").build(window, cx))
                    .on_click(runs(run, StartCommand::Close))
                    .child(Icon::Cross.in_colour(theme.muted)),
            )
            .child(rest)
            .into_any_element()
    }
}

/// The command that a plain shell runs first, while the open list shows it.
fn command(form: &FormView) -> Option<&CommandView> {
    match &form.sessions.as_ref()?.beside {
        BesideView::Command(command) => Some(command),
        BesideView::Agent(_) | BesideView::Nothing(_) => None,
    }
}

/// What a click on something does, which stays where it is: the keys go nowhere but where the state has them.
fn runs(
    run: &Run,
    command: StartCommand,
) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + use<> {
    let run = Rc::clone(run);
    once(move |window, cx| run(command.clone(), window, cx))
}

fn said(line: &'static str, theme: &Theme) -> Div {
    div()
        .min_h(px(80.))
        .flex()
        .flex_col()
        .gap(px(6.))
        .text_color(theme.text_2)
        .child(line)
}

fn under(words: &str, theme: &Theme) -> Div {
    div().text_color(theme.muted).child(words.to_owned())
}

fn no_project(view: &NoProjectView, theme: &Theme, run: &Run) -> Div {
    let hover = theme.hover;
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .text_color(theme.text_2)
        .line_height(gpui::relative(1.6))
        .child(view.is)
        .child(view.keeps)
        .child(
            div()
                .mt(px(4.))
                .flex()
                .items_center()
                .gap(px(10.))
                .rounded(px(9.))
                .bg(theme.raised)
                .pl(px(12.))
                .pr(px(6.))
                .py(px(8.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .font_family(theme.mono.clone())
                        .text_size(theme.small_size)
                        .text_color(theme.text)
                        .child(view.command.clone()),
                )
                .child(
                    div()
                        .id("copy-command")
                        .flex_none()
                        .px(px(9.))
                        .py(px(4.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .text_color(theme.accent_text)
                        .hover(move |style| style.bg(hover))
                        .on_click(runs(run, StartCommand::CopyCommand))
                        .child("Copy"),
                ),
        )
}
