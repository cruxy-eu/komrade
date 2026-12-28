//! What macOS knows of the key that is pressed now, and gpui does not say: what it types while ⌘ is held, and its place
//! on the keyboard.

use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSEventModifierFlags, NSEventType};

use crate::typed::{TypedKey, digit_at};

/// The key whose press the app handles now, or none when it handles something else.
pub(crate) fn pressed_now() -> Option<TypedKey> {
    let application = NSApplication::sharedApplication(MainThreadMarker::new()?);
    let event = application.currentEvent()?;
    if event.r#type() != NSEventType::KeyDown {
        return None;
    }
    let held = event.modifierFlags() & (NSEventModifierFlags::Shift | NSEventModifierFlags::Option);
    let character = event.charactersByApplyingModifiers(held);
    Some(TypedKey {
        character: character.map(|it| it.to_string()),
        digit: digit_at(event.keyCode()),
    })
}

/// What the key whose press the app handles now types with the shift and the option key that I hold, whatever else I hold.
pub(crate) fn typed_now() -> Option<String> {
    pressed_now()?.character
}

/// Whether the key whose press the app handles now comes again because I hold it down.
pub(crate) fn is_held() -> bool {
    let event = MainThreadMarker::new()
        .and_then(|main| NSApplication::sharedApplication(main).currentEvent());
    event.is_some_and(|event| event.r#type() == NSEventType::KeyDown && event.isARepeat())
}
