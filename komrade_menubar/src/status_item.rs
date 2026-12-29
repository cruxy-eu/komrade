//! The item in the macOS menu bar.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use komrade_questions_client::{Terminals, Waiting};
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSCellImagePosition, NSEventMask, NSImage,
    NSMenu, NSMenuItem, NSStatusBar, NSStatusItem, NSVariableStatusItemLength,
};
use objc2_foundation::{NSDate, NSDefaultRunLoopMode, NSString};

use komrade_menubar::daemon::{Command, DaemonProbe, DaemonStatus};
use komrade_menubar::waiting;

/// The command picked from the menu and not yet sent to the daemon.
type Picked = Rc<Cell<Option<Command>>>;

define_class!(
    /// What the menu's command items send their action to: it notes the
    /// command, for the item's loop to send to the daemon.
    // SAFETY: `NSObject` has no subclassing requirements, and the class
    // does not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "KomradeMenuTarget"]
    #[ivars = Picked]
    struct MenuTarget;

    impl MenuTarget {
        #[unsafe(method(startPolling:))]
        fn start_polling(&self, _sender: Option<&AnyObject>) {
            self.ivars().set(Some(Command::Start));
        }

        #[unsafe(method(stopPolling:))]
        fn stop_polling(&self, _sender: Option<&AnyObject>) {
            self.ivars().set(Some(Command::Stop));
        }

        #[unsafe(method(enableGithubPolling:))]
        fn enable_github_polling(&self, _sender: Option<&AnyObject>) {
            self.ivars().set(Some(Command::EnableGithub));
        }

        #[unsafe(method(disableGithubPolling:))]
        fn disable_github_polling(&self, _sender: Option<&AnyObject>) {
            self.ivars().set(Some(Command::DisableGithub));
        }
    }
);

impl MenuTarget {
    fn new(mtm: MainThreadMarker, picked: Picked) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(picked);
        // SAFETY: `init` of `NSObject` takes no arguments and never fails.
        unsafe { msg_send![super(this), init] }
    }

    /// The action that notes `command`.
    fn action(command: Command) -> Sel {
        match command {
            Command::Start => sel!(startPolling:),
            Command::Stop => sel!(stopPolling:),
            Command::EnableGithub => sel!(enableGithubPolling:),
            Command::DisableGithub => sel!(disableGithubPolling:),
        }
    }
}

/// The menu bar item: an icon for the daemon's state with the number of what
/// waits for me, and a menu naming both, offering to start or stop the daemon's
/// polling, and to quit.
pub struct StatusItem {
    app: Retained<NSApplication>,
    item: Retained<NSStatusItem>,
    /// The menu's first line, naming the state.
    state_line: Retained<NSMenuItem>,
    /// The line below it, naming what waits for me. Hidden when nothing does.
    waiting_line: Retained<NSMenuItem>,
    /// The menu's items for the commands; shown when the daemon offers them.
    commands: Vec<(Command, Retained<NSMenuItem>)>,
    picked: Picked,
    /// A menu item does not keep its target alive.
    _target: Retained<MenuTarget>,
    mtm: MainThreadMarker,
}

impl StatusItem {
    /// How often it looks at what the daemon said since.
    const LOOK_INTERVAL: Duration = Duration::from_secs(2);

    /// Put the item in the menu bar, with no Dock icon.
    pub fn new(mtm: MainThreadMarker) -> Self {
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        app.finishLaunching();

        let state_line = NSMenuItem::new(mtm);
        let waiting_line = NSMenuItem::new(mtm);
        waiting_line.setHidden(true);
        // SAFETY: `terminate:` is an action of `NSApplication`, which the
        // item reaches through the responder chain as it has no target.
        let quit = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc(),
                &NSString::from_str("Quit"),
                Some(sel!(terminate:)),
                &NSString::from_str("q"),
            )
        };
        let picked = Picked::default();
        let target = MenuTarget::new(mtm, Rc::clone(&picked));
        let commands: Vec<(Command, Retained<NSMenuItem>)> = Command::ALL
            .into_iter()
            .map(|command| {
                // SAFETY: the target implements the action, taking the
                // sender as its one argument, and outlives the item.
                let item = unsafe {
                    let item = NSMenuItem::initWithTitle_action_keyEquivalent(
                        mtm.alloc(),
                        &NSString::from_str(command.title()),
                        Some(MenuTarget::action(command)),
                        &NSString::new(),
                    );
                    item.setTarget(Some(&target));
                    item
                };
                (command, item)
            })
            .collect();

        let menu = NSMenu::new(mtm);
        menu.addItem(&state_line);
        menu.addItem(&waiting_line);
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        for (_, item) in &commands {
            menu.addItem(item);
        }
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        menu.addItem(&quit);

        let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        item.setMenu(Some(&menu));
        Self {
            app,
            item,
            state_line,
            waiting_line,
            commands,
            picked,
            _target: target,
            mtm,
        }
    }

    /// Show `status` as the icon, its tooltip and the menu's first line,
    /// and offer the commands that would change it. Show `waiting` as the number
    /// next to the icon and the line below that one.
    fn show(&self, status: DaemonStatus, waiting: Waiting, terminals: Terminals) {
        let state = status.state;
        let description = NSString::from_str(&status.description());
        self.state_line.setTitle(&description);
        let waits = waiting::description(waiting, terminals);
        self.waiting_line.setTitle(&NSString::from_str(&waits));
        self.waiting_line.setHidden(waits.is_empty());
        for (command, item) in &self.commands {
            item.setHidden(!status.offers(*command));
        }
        let Some(button) = self.item.button(self.mtm) else {
            return;
        };
        button.setToolTip(Some(&description));
        let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
            &NSString::from_str(state.symbol()),
            Some(&description),
        );
        match image {
            Some(image) => {
                // A template image follows the menu bar's light or dark look.
                image.setTemplate(true);
                button.setImage(Some(&image));
                button.setTitle(&NSString::from_str(&waiting::number(waiting)));
                button.setImagePosition(NSCellImagePosition::ImageLeading);
            }
            // A system without the symbol names the state in words.
            None => {
                button.setImage(None);
                let title = format!("{description} {}", waiting::number(waiting));
                button.setTitle(&NSString::from_str(title.trim_end()));
            }
        }
    }

    /// Show the daemon's state until the item is quit, looking at `probe`
    /// again every [`Self::LOOK_INTERVAL`], and at once after sending it a
    /// command picked from the menu.
    pub fn run(self, mut probe: DaemonProbe) -> ! {
        let mut shown = None;
        loop {
            autoreleasepool(|_| {
                let status = match self.picked.take() {
                    Some(command) => probe.send(command),
                    None => probe.status(),
                };
                let waits = match &*probe.questions() {
                    Some(list) => (list.waiting(), list.terminals),
                    // The state of the daemon says why.
                    None => (Waiting::default(), Terminals::Known),
                };
                let now = (status, waits);
                if shown != Some(now) {
                    if shown.map(|(status, _)| status) != Some(status) {
                        println!("{}", status.description());
                    }
                    self.show(status, waits.0, waits.1);
                    shown = Some(now);
                }
                self.handle_events(Self::LOOK_INTERVAL);
            });
        }
    }

    /// Hand the application its events, such as clicks on the item, for
    /// `duration`, or until a command is picked from the menu.
    fn handle_events(&self, duration: Duration) {
        let until = NSDate::dateWithTimeIntervalSinceNow(duration.as_secs_f64());
        // SAFETY: the mode is a constant of Foundation.
        let mode = unsafe { NSDefaultRunLoopMode };
        while let Some(event) = self.app.nextEventMatchingMask_untilDate_inMode_dequeue(
            NSEventMask::Any,
            Some(&until),
            mode,
            true,
        ) {
            self.app.sendEvent(&event);
            if self.picked.get().is_some() {
                return;
            }
        }
    }
}
