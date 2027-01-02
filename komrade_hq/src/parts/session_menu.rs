//! The menu of the session in front, and its question before it ends one.

use std::rc::Rc;

use gpui::{AnyElement, Window, div, point, prelude::*, px};
use komrade_hq_shell::{MenuAt, MenuCommand, MenuLine, SessionMenuView, ShellCommand};
use komrade_hq_theme::bits::once;
use komrade_hq_theme::{Icon, Theme};

use super::factories::OnShell;
use super::over::{DropsFrom, dropped, heading, line_of_a_menu};

const WIDTH: f32 = 240.;

/// The menu under its button, or where I pressed the mouse. It is drawn at the right end of what holds it.
pub(crate) fn session_menu(
    view: &SessionMenuView,
    window: &Window,
    theme: &Theme,
    run: &OnShell,
) -> AnyElement {
    let does = |command: MenuCommand| {
        let run = Rc::clone(run);
        move |window: &mut Window, cx: &mut gpui::App| {
            run(ShellCommand::Menu(command), window, cx);
        }
    };
    let lines = view.lines.iter().enumerate().map(|(at, line)| {
        let icon = match line.line {
            MenuLine::OpenInMyTerminal => Icon::Session,
            MenuLine::MoveTheTab(_) => Icon::Files,
            MenuLine::CloseTheTab => Icon::Cross,
            MenuLine::AskToEnd | MenuLine::End => Icon::Alert,
            MenuLine::KeepRunning => Icon::Tick,
        };
        let choose = does(MenuCommand::ChooseLine(line.line));
        line_of_a_menu(
            ("session-menu", at),
            Some(icon),
            &line.title,
            line.caps,
            at == view.at,
            theme,
        )
        .debug_selector(|| format!("{:?}", line.line))
        .on_click(once(choose))
    });
    let from = match view.opened {
        MenuAt::Button => DropsFrom::ItsRight,
        MenuAt::Pointer { x, y } => DropsFrom::Point(point(px(x as f32), px(y as f32))),
    };
    let menu = div()
        .w(px(WIDTH))
        .children(view.asks.as_ref().map(|asks| {
            // It is what I have to read here, so it is no quiet heading.
            heading(asks, theme).text_color(theme.text)
        }))
        .children(lines);
    dropped(menu, from, window, theme, Rc::new(does(MenuCommand::Close)))
}
