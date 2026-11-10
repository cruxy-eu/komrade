//! The item in the macOS menu bar.

use std::time::Duration;

use objc2::rc::{Retained, autoreleasepool};
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSEventMask, NSImage, NSMenu, NSMenuItem,
    NSStatusBar, NSStatusItem, NSVariableStatusItemLength,
};
use objc2_foundation::{NSDate, NSDefaultRunLoopMode, NSString};

use crate::daemon::{DaemonProbe, DaemonState};

/// The menu bar item: an icon for the daemon's state, and a menu naming the
/// state and offering to quit.
pub struct StatusItem {
    app: Retained<NSApplication>,
    item: Retained<NSStatusItem>,
    /// The menu's first line, naming the state.
    state_line: Retained<NSMenuItem>,
    mtm: MainThreadMarker,
}

impl StatusItem {
    /// How often the daemon is asked for its state.
    const POLL_INTERVAL: Duration = Duration::from_secs(2);

    /// Put the item in the menu bar, with no Dock icon.
    pub fn new(mtm: MainThreadMarker) -> Self {
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        app.finishLaunching();

        let state_line = NSMenuItem::new(mtm);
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
        let menu = NSMenu::new(mtm);
        menu.addItem(&state_line);
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        menu.addItem(&quit);

        let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        item.setMenu(Some(&menu));
        Self {
            app,
            item,
            state_line,
            mtm,
        }
    }

    /// Show `state` as the icon, its tooltip and the menu's first line.
    fn show(&self, state: DaemonState) {
        let description = NSString::from_str(state.description());
        self.state_line.setTitle(&description);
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
                button.setTitle(&NSString::new());
            }
            // A system without the symbol names the state in words.
            None => {
                button.setImage(None);
                button.setTitle(&description);
            }
        }
    }

    /// Show the daemon's state until the item is quit, asking `probe` again
    /// every [`Self::POLL_INTERVAL`].
    pub fn run(self, probe: DaemonProbe) -> ! {
        let mut shown = None;
        loop {
            autoreleasepool(|_| {
                let state = probe.state();
                if shown != Some(state) {
                    println!("{}", state.description());
                    self.show(state);
                    shown = Some(state);
                }
                self.handle_events(Self::POLL_INTERVAL);
            });
        }
    }

    /// Hand the application its events, such as clicks on the item, for
    /// `duration`.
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
        }
    }
}
