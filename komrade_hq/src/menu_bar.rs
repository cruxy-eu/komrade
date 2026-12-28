//! The menus of the app in the menu bar of macOS.
//!
//! macOS offers a key to the window first, and to the menus when nobody there took it. So the keys of the menus only
//! show what a menu does, and take none from the window or from a session.

use gpui::{Action, App, KeyBinding, Menu, MenuItem, SystemMenuType, actions};
use komrade_hq_shell::{COMMANDS, ShellCommand};

actions!(
    komrade_hq,
    [
        /// Quit the app. Every session goes on.
        Quit,
        Hide,
        HideOthers,
        ShowAll,
        /// Run [`ShellCommand::Refresh`].
        Refresh,
        /// Open the lines of Display options.
        DisplayOptions,
    ]
);

/// No part of the window has this name, so gpui gives the keys that are bound to it to the menus alone.
const MENUS: &str = "KomradeHqMenus";

/// The menus, whose first one macOS names after the app.
fn menus() -> [Menu; 2] {
    [
        Menu::new("komrade HQ").items([
            MenuItem::os_submenu("Services", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action("Hide komrade HQ", Hide),
            MenuItem::action("Hide Others", HideOthers),
            MenuItem::action("Show All", ShowAll),
            MenuItem::separator(),
            MenuItem::action("Quit komrade HQ", Quit),
        ]),
        Menu::new("View").items([
            MenuItem::action("Refresh", Refresh),
            MenuItem::action("Display options", DisplayOptions),
        ]),
    ]
}

/// Puts the menus of the app in the menu bar.
pub(crate) fn install(cx: &mut App) {
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, Some(MENUS)),
        KeyBinding::new("cmd-h", Hide, Some(MENUS)),
        KeyBinding::new("alt-cmd-h", HideOthers, Some(MENUS)),
    ]);
    let refresh = COMMANDS
        .iter()
        .find(|it| it.command == ShellCommand::Refresh);
    let keys = refresh.map_or(&[][..], |it| it.keys);
    cx.bind_keys(
        keys.iter()
            .map(|key| KeyBinding::new(key, Refresh, Some(MENUS))),
    );
    cx.set_menus(menus());
}

/// The items that run a command of the shell. macOS greys one out while the window has no listener for it.
pub(crate) fn of_the_shell() -> [(Box<dyn Action>, ShellCommand); 2] {
    [
        (Box::new(Refresh), ShellCommand::Refresh),
        (
            Box::new(DisplayOptions),
            ShellCommand::Open(komrade_hq_shell::Page::DISPLAY_OPTIONS),
        ),
    ]
}
