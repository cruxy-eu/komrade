use dioxus::prelude::*;

/// The user's theme preference, persisted in `localStorage`.
#[derive(Clone, Copy, PartialEq)]
enum Theme {
    Light,
    Dark,
    System,
}

impl Theme {
    fn as_str(self) -> &'static str {
        match self {
            Theme::Light => "light",
            Theme::Dark => "dark",
            Theme::System => "system",
        }
    }

    fn from_str(s: &str) -> Self {
        match s {
            "light" => Theme::Light,
            "dark" => Theme::Dark,
            _ => Theme::System,
        }
    }
}

const OPTIONS: [(Theme, &str); 3] = [
    (Theme::Light, "Light"),
    (Theme::Dark, "Dark"),
    (Theme::System, "System"),
];

/// Light/dark/system theme switcher. Toggles `.dark` on `<html>` and persists
/// the choice; "System" follows the OS via `prefers-color-scheme`.
#[component]
pub fn ThemeSwitcher() -> Element {
    let mut theme = use_signal(stored_theme);

    // Re-apply whenever the preference changes (and on first render).
    use_effect(move || apply_theme(theme()));

    rsx! {
        div { class: "flex gap-1 rounded border border-border p-1",
            for (option, label) in OPTIONS {
                button {
                    class: if theme() == option {
                        "flex-1 rounded bg-surface-hover px-2 py-1 text-xs text-fg"
                    } else {
                        "flex-1 rounded px-2 py-1 text-xs text-muted hover:text-fg"
                    },
                    onclick: move |_| {
                        theme.set(option);
                        store_theme(option);
                    },
                    "{label}"
                }
            }
        }
    }
}

fn stored_theme() -> Theme {
    local_storage()
        .and_then(|s| s.get_item("theme").ok().flatten())
        .map(|v| Theme::from_str(&v))
        .unwrap_or(Theme::System)
}

fn store_theme(theme: Theme) {
    if let Some(storage) = local_storage() {
        let _ = storage.set_item("theme", theme.as_str());
    }
}

fn apply_theme(theme: Theme) {
    let dark = match theme {
        Theme::Light => false,
        Theme::Dark => true,
        Theme::System => system_prefers_dark(),
    };
    if let Some(element) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.document_element())
    {
        let classes = element.class_list();
        if dark {
            let _ = classes.add_1("dark");
        } else {
            let _ = classes.remove_1("dark");
        }
    }
}

fn system_prefers_dark() -> bool {
    web_sys::window()
        .and_then(|w| w.match_media("(prefers-color-scheme: dark)").ok().flatten())
        .map(|m| m.matches())
        .unwrap_or(false)
}

fn local_storage() -> Option<web_sys::Storage> {
    web_sys::window().and_then(|w| w.local_storage().ok().flatten())
}
