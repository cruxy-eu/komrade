//! What can be filled in, what it was read as, and what will be made of it.

use gpui::{Div, ElementId, Entity, FontWeight, SharedString, Stateful, div, prelude::*, px};
use gpui_component::input::{Input, InputState};
use gpui_component::tooltip::Tooltip;
use komrade_hq_shell::words;
use komrade_hq_theme::bits::letter_mark;
use komrade_hq_theme::{Icon, Theme};

use super::{Around, Run, StartPane, menu, runs};
use crate::menu::MenuOf;
use crate::state::{Field, StartCommand};
use crate::view::{
    AdvancedView, BaseView, ButtonView, CommandView, FormView, HalfWayView, MadeView, ResultLine,
    Symbol,
};

/// The height of a control of the mockup, and of one under "Advanced".
const CONTROL_HEIGHT: f32 = 40.;
const LOW_CONTROL_HEIGHT: f32 = 36.;

/// The room that the results have at least, so that the dialog does not jump as I type.
const RESULTS_HEIGHT: f32 = 128.;

pub(super) fn icon(symbol: Symbol) -> Icon {
    match symbol {
        Symbol::New => Icon::Plus,
        Symbol::Name => Icon::Text,
        Symbol::Folder => Icon::Folder,
        Symbol::Branch | Symbol::Workspace => Icon::Branch,
        Symbol::PullRequest => Icon::PullRequest,
        Symbol::Issue => Icon::Issue,
        Symbol::Alert => Icon::Alert,
        Symbol::Shell => Icon::Session,
        Symbol::Nothing => Icon::NoChecks,
    }
}

pub(super) fn form(
    pane: &StartPane,
    form: &FormView,
    around: Around,
    theme: &Theme,
    run: &Run,
) -> Div {
    let place = labelled("Project", theme)
        .child(project(form, theme, run))
        .children(menu::under_the_project(pane, form, theme, run));
    if let Some(half_way) = &form.half_way {
        return div()
            .flex()
            .flex_col()
            .child(self::half_way(half_way, theme))
            .child(buttons(form, theme, run));
    }
    div()
        .flex()
        .flex_col()
        .child(place)
        .child(start_from(pane, form, theme, run))
        .child(results(form, around, theme, run))
        .child(
            labelled("First session", theme)
                .child(session(form, theme, run))
                .children(menu::above(pane, form, MenuOf::Session, theme, run)),
        )
        .children(
            form.command
                .as_ref()
                .map(|it| command(pane, it, form, theme)),
        )
        .child(advanced_line(form, theme, run))
        .children(
            form.advanced
                .as_ref()
                .map(|it| advanced(pane, it, form, theme)),
        )
        .children(form.problem.as_ref().map(|problem| {
            div()
                .mt(px(16.))
                .px(px(12.))
                .py(px(9.))
                .rounded(px(8.))
                .bg(theme.red_soft)
                .text_color(theme.text)
                .child(problem.clone())
        }))
        .child(buttons(form, theme, run))
}

fn labelled(label: &'static str, theme: &Theme) -> Div {
    div().relative().min_w_0().child(
        div()
            .h(px(26.))
            .mb(px(4.))
            .flex()
            .items_center()
            .text_color(theme.muted)
            .child(label),
    )
}

/// Whether the keys are at `field`, or in the list that dropped down from it.
fn has_the_keys(form: &FormView, field: Field) -> bool {
    form.field == field
}

/// A box that something is filled in, with a ring around it while the keys are there.
fn control(id: impl Into<ElementId>, height: f32, is_here: bool, theme: &Theme) -> Stateful<Div> {
    let ring = if is_here {
        theme.accent
    } else {
        gpui::transparent_black()
    };
    div()
        .id(id)
        .h(px(height))
        .w_full()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(12.))
        .rounded(px(9.))
        .border_1()
        .border_color(ring)
        .bg(theme.raised)
        .whitespace_nowrap()
}

/// A box that opens the list `of` when it is clicked.
fn opens(id: &'static str, of: MenuOf, is_here: bool, theme: &Theme, run: &Run) -> Stateful<Div> {
    let hover = theme.hover;
    control(id, CONTROL_HEIGHT, is_here, theme)
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        .on_click(runs(run, StartCommand::ToggleMenu { of }))
}

fn chevron(theme: &Theme) -> Div {
    div()
        .ml_auto()
        .flex_none()
        .child(Icon::ChevronDown.in_colour(theme.muted))
}

fn project(form: &FormView, theme: &Theme, run: &Run) -> impl IntoElement + use<> {
    let is_here = has_the_keys(form, Field::Project);
    let letter: String = form
        .project
        .chars()
        .take(1)
        .flat_map(char::to_uppercase)
        .collect();
    opens("project", MenuOf::Project, is_here, theme, run)
        .child(letter_mark(letter, theme))
        .child(div().truncate().child(form.project.clone()))
        .child(chevron(theme))
}

fn start_from(pane: &StartPane, form: &FormView, theme: &Theme, run: &Run) -> Div {
    div()
        .relative()
        .mt(px(18.))
        .child(
            div()
                .h(px(26.))
                .mb(px(4.))
                .flex()
                .items_center()
                .justify_between()
                .text_color(theme.muted)
                .child("Start from")
                .child(base(form, theme, run)),
        )
        .children(menu::under_the_base(pane, form, theme, run))
        .child(
            control(
                "start-from",
                CONTROL_HEIGHT,
                has_the_keys(form, Field::StartFrom),
                theme,
            )
            .child(Icon::Search.in_colour(theme.muted))
            .child(input(&pane.start_from, form)),
        )
}

fn input(field: &Entity<InputState>, form: &FormView) -> Div {
    let input = Input::new(field)
        .appearance(false)
        .bordered(false)
        .px_0()
        .disabled(matches!(form.button, ButtonView::Running(_)));
    div().flex_1().min_w_0().child(input)
}

fn base(form: &FormView, theme: &Theme, run: &Run) -> Stateful<Div> {
    let line = div()
        .id("base")
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(7.))
        .py(px(2.))
        .rounded(px(6.))
        .border_1()
        .border_color(if has_the_keys(form, Field::Base) {
            theme.accent
        } else {
            gpui::transparent_black()
        });
    let raised = theme.raised;
    match &form.base {
        BaseView::Reading => line,
        BaseView::NotKnown => line.text_color(theme.faint).child("not known"),
        BaseView::AsItIs => decided(line, "as it is".to_owned(), theme),
        BaseView::GoesInto(base) => decided(line, format!("into {base}"), theme),
        BaseView::Chosen(base) => line
            .cursor_pointer()
            .text_color(theme.text_2)
            .font_family(theme.mono.clone())
            .text_size(theme.small_size)
            .hover(move |style| style.bg(raised))
            .on_click(runs(run, StartCommand::ToggleMenu { of: MenuOf::Base }))
            .child(Icon::Branch.in_colour(theme.muted))
            .child(base.clone())
            .child(Icon::ChevronDown.in_colour(theme.muted)),
    }
}

/// What a branch that is there starts from, which I cannot choose.
fn decided(line: Stateful<Div>, words: String, theme: &Theme) -> Stateful<Div> {
    line.text_color(theme.faint)
        .font_family(theme.mono.clone())
        .text_size(theme.small_size)
        .tooltip(|window, cx| {
            Tooltip::new("A branch that exists is checked out as it is").build(window, cx)
        })
        .child(words)
}

fn results(form: &FormView, around: Around, theme: &Theme, run: &Run) -> Div {
    let quiet =
        |words: SharedString, colour| div().px(px(12.)).py(px(9.)).text_color(colour).child(words);
    let lines = form.results.lines.iter().enumerate();
    div()
        .min_h(px(RESULTS_HEIGHT))
        .pt(px(8.))
        .pb(px(18.))
        .children(
            form.results
                .which_one
                .as_ref()
                .map(|it| quiet(it.clone().into(), theme.faint).pb(px(2.))),
        )
        .children(
            form.results
                .hint
                .map(|it| quiet(it.into(), theme.faint).line_height(gpui::relative(1.7))),
        )
        .children(lines.map(|(at, line)| result(at, line, around, theme, run)))
        .children(
            form.results
                .note
                .as_ref()
                .map(|it| quiet(it.clone().into(), theme.muted)),
        )
        .children(form.makes.as_ref().map(|it| makes(it, theme)))
}

fn result(
    at: usize,
    line: &ResultLine,
    around: Around,
    theme: &Theme,
    run: &Run,
) -> impl IntoElement + use<> {
    let under = match line.as_of {
        Some(at) => {
            let moment = words::moment(at, around.now, around.zone);
            format!("{}, as of {moment}", line.under)
        }
        None => line.under.clone(),
    };
    let hover = theme.hover;
    let ask_once = line.asks_once.map(|label| {
        div()
            .id("ask-once")
            .flex_none()
            .mr(px(-9.))
            .px(px(9.))
            .py(px(4.))
            .rounded(px(6.))
            .cursor_pointer()
            .text_color(theme.accent_text)
            .hover(move |style| style.bg(hover))
            .on_click(runs(run, StartCommand::AskOnce))
            .child(label)
    });
    let why = line.why.clone();
    div()
        .id(("result", at))
        .flex()
        .items_center()
        .gap(px(11.))
        .px(px(12.))
        .py(px(8.))
        .rounded(px(8.))
        .when(line.is_chosen, |this| this.bg(theme.accent_soft))
        .when(!line.is_dull, |this| {
            this.cursor_pointer()
                .on_click(runs(run, StartCommand::ChooseProposal { at }))
        })
        .when_some(why, |this, why| {
            this.tooltip(move |window, cx| Tooltip::new(why.clone()).build(window, cx))
        })
        .child(icon(line.symbol).in_colour(theme.muted))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().truncate().child(line.title.clone()))
                .child(
                    div()
                        .truncate()
                        .text_size(theme.small_size)
                        .text_color(theme.muted)
                        .child(under),
                ),
        )
        .children(ask_once)
}

fn makes(made: &MadeView, theme: &Theme) -> Div {
    let line = |label: &'static str| {
        div().flex().child(
            div()
                .w(px(78.))
                .flex_none()
                .text_color(theme.faint)
                .child(label),
        )
    };
    let name = |name: &str| {
        div()
            .flex_shrink(1.)
            .min_w_0()
            .truncate()
            .font_family(theme.mono.clone())
            .text_size(theme.small_size)
            .text_color(theme.text_2)
            .child(name.to_owned())
    };
    let said = |words: &str| {
        div()
            .min_w_0()
            .text_color(theme.text_2)
            .child(words.to_owned())
    };
    div()
        .px(px(12.))
        .pt(px(10.))
        .flex()
        .flex_col()
        .gap(px(3.))
        .text_size(px(12.5))
        .child(line("Workspace").child(name(&made.workspace)))
        .child(
            line("Branch").child(name(&made.branch)).child(
                div()
                    .flex_none()
                    .pl(px(7.))
                    .text_color(theme.faint)
                    .child(made.in_repositories.clone()),
            ),
        )
        .children(made.from.as_ref().map(|it| line("From").child(said(it))))
        .children(made.first.as_ref().map(|it| line("First").child(said(it))))
}

fn session(form: &FormView, theme: &Theme, run: &Run) -> impl IntoElement + use<> {
    let is_here = has_the_keys(form, Field::Session);
    opens("session", MenuOf::Session, is_here, theme, run)
        .children(
            form.session
                .symbol
                .map(|it| icon(it).in_colour(theme.muted)),
        )
        .child(form.session.label.clone())
        .child(
            div()
                .truncate()
                .text_size(px(12.5))
                .text_color(theme.muted)
                .child(form.session.hint.clone()),
        )
        .child(chevron(theme))
}

fn command(pane: &StartPane, _: &CommandView, form: &FormView, theme: &Theme) -> Stateful<Div> {
    control(
        "command",
        LOW_CONTROL_HEIGHT,
        has_the_keys(form, Field::Command),
        theme,
    )
    .mt(px(8.))
    .font_family(theme.mono.clone())
    .child(input(&pane.command, form))
}

fn advanced_line(form: &FormView, theme: &Theme, run: &Run) -> Div {
    let bright = theme.text;
    let chevron = match form.advanced {
        Some(_) => Icon::ChevronDown,
        None => Icon::Chevron,
    };
    let ring = if has_the_keys(form, Field::Advanced) {
        theme.accent
    } else {
        gpui::transparent_black()
    };
    div().mt(px(14.)).flex().child(
        div()
            .id("advanced")
            .ml(px(-7.))
            .px(px(6.))
            .py(px(2.))
            .rounded(px(6.))
            .border_1()
            .border_color(ring)
            .flex()
            .items_center()
            .gap(px(6.))
            .cursor_pointer()
            .text_color(theme.muted)
            .hover(move |style| style.text_color(bright))
            .on_click(runs(run, StartCommand::ToggleAdvanced))
            .child("Advanced")
            .child(chevron.in_colour(theme.muted)),
    )
}

fn advanced(pane: &StartPane, _: &AdvancedView, form: &FormView, theme: &Theme) -> Div {
    let field = |label: &'static str, id: &'static str, at: Field, field: &Entity<InputState>| {
        labelled(label, theme).flex_1().child(
            control(id, LOW_CONTROL_HEIGHT, has_the_keys(form, at), theme)
                .font_family(theme.mono.clone())
                .child(input(field, form)),
        )
    };
    div()
        .mt(px(6.))
        .flex()
        .gap(px(12.))
        .child(field("Name", "name", Field::Name, &pane.name))
        .child(field("Branch", "branch", Field::Branch, &pane.branch))
}

fn half_way(half_way: &HalfWayView, theme: &Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.orange)
                .child(half_way.title.clone()),
        )
        .child(
            div()
                .text_color(theme.text_2)
                .child(half_way.reason.clone()),
        )
        .child(div().text_color(theme.muted).child(half_way.go_on))
}

fn buttons(form: &FormView, theme: &Theme, run: &Run) -> Div {
    let button = |id: &'static str, label: &'static str| {
        div()
            .id(id)
            .h(px(38.))
            .px(px(15.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(px(9.))
            .font_weight(FontWeight::MEDIUM)
            .child(label)
    };
    let second = form.half_way.as_ref().and_then(|it| it.second_button);
    let hover = theme.hover;
    let last = match form.button {
        ButtonView::Off(label) | ButtonView::Running(label) => button("create", label)
            .bg(theme.raised)
            .text_color(theme.faint),
        ButtonView::On(label) => button("create", label)
            .bg(theme.accent)
            .text_color(gpui::white())
            .cursor_pointer()
            .tooltip(|window, cx| Tooltip::new("⌘↵").build(window, cx))
            .on_click(runs(run, StartCommand::Create)),
    };
    div()
        .mt(px(20.))
        .flex()
        .justify_end()
        .gap(px(10.))
        .children(second.map(|label| {
            button("open-workspace", label)
                .bg(theme.raised)
                .text_color(theme.text_2)
                .cursor_pointer()
                .hover(move |style| style.bg(hover))
                .on_click(runs(run, StartCommand::OpenWorkspace))
        }))
        .child(last)
}
