//! Whether macOS is set to show less motion.

use objc2_app_kit::NSWorkspace;

/// Whether I switched on "Reduce motion" in the settings of the system.
pub(crate) fn is_reduced() -> bool {
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}
