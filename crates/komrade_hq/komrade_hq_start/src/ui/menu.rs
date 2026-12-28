//! The lists that drop down in the dialog.

use gpui::{AnyElement, Div, ElementId, Stateful, deferred, div, prelude::*, px};
use gpui_component::input::Input;
use komrade_hq_theme::bits::letter_mark;
use komrade_hq_theme::{Icon, Theme};

use super::{Run, StartPane, form::icon, runs};
use crate::menu::ListOf;
use crate::state::StartCommand;
use crate::view::{BesideView, CommandView, FormView, MenuLine, MenuView, SessionsView, Symbol};

const LINE_HEIGHT: f32 = 34.;

/// How high the lines are together at most. The others are scrolled to.
const LINES_HEIGHT: f32 = 300.;

/// Over the dialog, which is over the window.
const PRIORITY: usize = 2;

/// The projects and their folders, under the one that is chosen.
pub(super) fn under_the_project(
    pane: &StartPane,
    form: &FormView,
    theme: &Theme,
    run: &Run,
) -> Option<AnyElement> {
    let menu = form.menu.as_ref();
    let menu = menu.filter(|menu| menu.of == ListOf::Project)?;
    let list = list(pane, menu, theme, run).top_full().mt(px(6.)).left_0();
    Some(on_top(list.w_full()))
}

/// The width of the sessions, at the left of what the one that is chosen starts with.
const SESSIONS_WIDTH: f32 = 200.;

/// Who starts first, above the control of that, where there is no room under it.
pub(super) fn above_the_session(
    pane: &StartPane,
    form: &FormView,
    theme: &Theme,
    run: &Run,
) -> Option<AnyElement> {
    let SessionsView { sessions, beside } = form.sessions.as_ref()?;
    let lines = sessions.iter().enumerate().map(|(at, (session, line))| {
        let choose = StartCommand::ChooseSession { session: *session };
        self::line(("session", at), line, choose, None, theme, run)
    });
    let beside = match beside {
        BesideView::Agent(settings) => {
            div().children(settings.iter().enumerate().map(|(at, (setting, line))| {
                let set = StartCommand::Set(*setting);
                div()
                    .children(line.heading.as_ref().map(|it| heading(it, theme)))
                    .child(self::line(("setting", at), line, set, None, theme, run))
            }))
        }
        BesideView::Command(view) => command(pane, view, theme, run),
        BesideView::Nothing(says) => heading(says, theme),
    };
    let list = panel(theme)
        // Over the control, which is 40 high, its label, which is 30, and the 6 between them.
        .bottom(px(76.))
        .left_0()
        .w_full()
        .flex()
        .child(div().w(px(SESSIONS_WIDTH)).flex_none().children(lines))
        .child(
            beside
                .flex_1()
                .min_w_0()
                .ml(px(6.))
                .pl(px(6.))
                .border_l_1()
                .border_color(theme.line_2),
        );
    Some(on_top(list))
}

/// What a plain shell runs first.
fn command(pane: &StartPane, view: &CommandView, theme: &Theme, run: &Run) -> Div {
    let field = Input::new(&pane.command)
        .appearance(false)
        .bordered(false)
        .px_0();
    div().child(heading(view.caption, theme)).child(
        div()
            .id("command")
            .debug_selector(|| "the command".to_owned())
            .on_click(runs(run, StartCommand::GoToCommand))
            .mx(px(10.))
            .my(px(4.))
            .h(px(32.))
            .px(px(10.))
            .flex()
            .items_center()
            .rounded(px(6.))
            .bg(theme.bg)
            .font_family(theme.mono.clone())
            .child(div().flex_1().min_w_0().child(field)),
    )
}

/// The branches to start from, at the right edge under the one that is chosen.
pub(super) fn under_the_base(
    pane: &StartPane,
    form: &FormView,
    theme: &Theme,
    run: &Run,
) -> Option<AnyElement> {
    let menu = form.menu.as_ref().filter(|menu| menu.of == ListOf::Base)?;
    let list = list(pane, menu, theme, run).top(px(30.)).right_0();
    Some(on_top(list.w(px(320.))))
}

fn on_top(list: Stateful<Div>) -> AnyElement {
    deferred(list).with_priority(PRIORITY).into_any_element()
}

fn list(pane: &StartPane, menu: &MenuView, theme: &Theme, run: &Run) -> Stateful<Div> {
    let search = div()
        .h(px(36.))
        .mb(px(4.))
        .px(px(10.))
        .flex()
        .items_center()
        .gap(px(9.))
        .child(Icon::Search.in_colour(theme.faint))
        .child(
            div().flex_1().min_w_0().child(
                Input::new(&pane.search)
                    .appearance(false)
                    .bordered(false)
                    .px_0(),
            ),
        );
    let lines = menu.lines.iter().enumerate();
    panel(theme)
        .child(search)
        .child(
            div()
                .id("menu-lines")
                .max_h(px(LINES_HEIGHT))
                .overflow_y_scroll()
                .track_scroll(&pane.lines)
                .children(lines.map(|(at, line)| {
                    let heading = line.heading.as_ref().map(|it| self::heading(it, theme));
                    let is_a_project = menu.of == ListOf::Project && line.symbol.is_none();
                    let mark = is_a_project.then(|| letter_mark(letter(&line.label), theme));
                    let choose = StartCommand::ChooseLine { at };
                    div().flex_none().children(heading).child(self::line(
                        ("line", at),
                        line,
                        choose,
                        mark,
                        theme,
                        run,
                    ))
                })),
        )
        .children(menu.note.as_ref().map(|note| {
            div()
                .px(px(10.))
                .pt(px(9.))
                .pb(px(3.))
                .text_size(theme.small_size)
                .text_color(theme.faint)
                .child(note.clone())
        }))
}

/// The box of whatever is open over the dialog.
fn panel(theme: &Theme) -> Stateful<Div> {
    div()
        .id("menu")
        .occlude()
        .absolute()
        .p(px(6.))
        .rounded(px(11.))
        .border_1()
        .border_color(theme.line_2)
        .bg(theme.overlay)
        .shadow_lg()
        .text_color(theme.text_2)
        .on_any_mouse_down(|_, window, cx| {
            // The keys stay where they are.
            window.prevent_default();
            cx.stop_propagation();
        })
}

/// The first letter of a project, which stands before it.
pub(super) fn letter(name: &str) -> String {
    let first = name.chars().take(1);
    first.flat_map(char::to_uppercase).collect()
}

/// What stands above the first line of several that belong together.
fn heading(text: &str, theme: &Theme) -> Div {
    div()
        .px(px(10.))
        .pt(px(9.))
        .pb(px(3.))
        .text_size(theme.small_size)
        .text_color(theme.faint)
        .child(text.to_owned())
}

fn line(
    id: impl Into<ElementId>,
    line: &MenuLine,
    command: StartCommand,
    mark: Option<Div>,
    theme: &Theme,
    run: &Run,
) -> Stateful<Div> {
    let hover = theme.hover;
    let is_below_one = line.symbol == Some(Symbol::Folder);
    div()
        .id(id)
        .h(px(LINE_HEIGHT))
        .w_full()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(10.))
        .when(is_below_one, |this| this.pl(px(38.)))
        .rounded(px(7.))
        .whitespace_nowrap()
        .cursor_pointer()
        .map(|this| match line.is_at {
            true => this.bg(theme.select).text_color(theme.text),
            false => this.hover(move |style| style.bg(hover)),
        })
        .on_click(runs(run, command))
        .children(mark)
        .children(line.symbol.map(|it| icon(it).in_colour(theme.muted)))
        .child(
            div()
                .min_w_0()
                .truncate()
                .when(line.is_name, |this| {
                    this.font_family(theme.mono.clone())
                        .text_size(theme.small_size)
                })
                .child(line.label.clone()),
        )
        .child(
            div()
                .ml_auto()
                .flex_none()
                .pl(px(14.))
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(theme.small_size)
                .text_color(theme.faint)
                .child(div().min_w_0().truncate().child(line.hint.clone()))
                .children(line.is_chosen.then(|| Icon::Tick.in_colour(theme.text))),
        )
}
