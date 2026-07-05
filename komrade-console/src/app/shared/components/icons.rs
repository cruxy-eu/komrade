use dioxus::prelude::*;

/// Strongly-typed icon set.
#[derive(Clone, Copy, PartialEq)]
pub enum IconName {
    External,
    Trash,
    Copy,
    Check,
    Play,
    Pause,
    Plus,
    Kebab,
}

/// Renders an [`IconName`] as an inline SVG (`size-4`, inherits `currentColor`).
#[component]
pub fn Icon(name: IconName, #[props(default)] class: String) -> Element {
    rsx! {
        svg {
            class: "size-4 {class}",
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "2",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            {match name {
                IconName::External => rsx! {
                    path { d: "M15 3h6v6" }
                    path { d: "M10 14 21 3" }
                    path { d: "M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6" }
                },
                IconName::Trash => rsx! {
                    path { d: "M3 6h18" }
                    path { d: "M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6" }
                    path { d: "M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2" }
                    path { d: "M10 11v6" }
                    path { d: "M14 11v6" }
                },
                IconName::Copy => rsx! {
                    rect { x: "9", y: "9", width: "13", height: "13", rx: "2", ry: "2" }
                    path { d: "M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" }
                },
                IconName::Check => rsx! {
                    path { d: "M20 6 9 17l-5-5" }
                },
                IconName::Play => rsx! {
                    path { d: "M6 3 20 12 6 21Z" }
                },
                IconName::Pause => rsx! {
                    rect { x: "6", y: "4", width: "4", height: "16", rx: "1" }
                    rect { x: "14", y: "4", width: "4", height: "16", rx: "1" }
                },
                IconName::Plus => rsx! {
                    path { d: "M12 5v14" }
                    path { d: "M5 12h14" }
                },
                IconName::Kebab => rsx! {
                    circle { cx: "12", cy: "5", r: "1" }
                    circle { cx: "12", cy: "12", r: "1" }
                    circle { cx: "12", cy: "19", r: "1" }
                },
            }}
        }
    }
}
