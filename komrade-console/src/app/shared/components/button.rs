use dioxus::prelude::*;

/// Visual style of a [`Button`].
#[derive(Clone, Copy, PartialEq, Default)]
pub enum ButtonVariant {
    /// Bordered, neutral.
    #[default]
    Default,
    /// Borderless, subtle (good for icon-only buttons).
    Ghost,
    /// Destructive action.
    Danger,
}

impl ButtonVariant {
    fn classes(self) -> &'static str {
        match self {
            ButtonVariant::Default => "border border-border text-fg hover:bg-surface-hover",
            ButtonVariant::Ghost => "text-muted hover:text-fg",
            ButtonVariant::Danger => "border border-danger text-danger hover:bg-danger/10",
        }
    }
}

#[component]
pub fn Button(
    #[props(default)] variant: ButtonVariant,
    onclick: EventHandler<MouseEvent>,
    children: Element,
) -> Element {
    rsx! {
        button {
            class: "inline-flex cursor-pointer items-center gap-1.5 rounded px-2.5 py-1 text-sm {variant.classes()}",
            onclick: move |event| onclick.call(event),
            {children}
        }
    }
}
