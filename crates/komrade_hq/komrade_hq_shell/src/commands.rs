//! The named commands of a feature: one table that its keys, the palette and the list of every key are made of.

use crate::keymap::Focus;
use crate::palette::{Mark, Offer, Symbol, Then};

/// What a command is about. The list of every key has the commands in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    GoTo,
    Workspace,
    Tabs,
    Changes,
    Questions,
    WalkieTalkie,
    Journal,
    Window,
}

impl Group {
    pub const ALL: [Self; 8] = [
        Self::GoTo,
        Self::Workspace,
        Self::Tabs,
        Self::Changes,
        Self::Questions,
        Self::WalkieTalkie,
        Self::Journal,
        Self::Window,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::GoTo => "Go to",
            Self::Workspace => "Workspace",
            Self::Tabs => "Tabs and panes",
            Self::Changes => "Changes",
            Self::Questions => "Hotline",
            Self::WalkieTalkie => "Walkie Talkie",
            Self::Journal => "Journal",
            Self::Window => "Window",
        }
    }
}

/// What a command is to me, as its feature says it. The palette has the commands in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// It does something that I want often.
    Often,
    /// It does something.
    Acts,
    /// It only moves me, or folds what is around me. That takes a key: the palette lists it once I type.
    Moves,
}

/// Where the keys of a command work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reach {
    /// While the keys are in the window.
    Window,
    /// Also while they are in a text field.
    Fields,
}

/// What a key does while I hold it down, after it ran its command once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WhenHeld {
    Nothing,
    /// It runs the command again and again.
    Repeats,
}

/// How a command with a key is in the list of every key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Listed {
    WithALine,
    /// One line stands for several commands, and is no command itself.
    WithOthers,
}

/// A command `C` of a feature whose state is `S`, with its name and its keys.
#[derive(Debug, Clone, Copy)]
pub struct Named<C, S> {
    /// What it is called. No two commands of the app have one name.
    pub name: &'static str,
    pub group: Group,
    pub kind: Kind,
    /// Its icon in the palette, or none when no icon says what it does.
    pub symbol: Option<Symbol>,
    /// Its keys as their caps read, or nothing for a command without one: `J ↓`.
    pub caps: &'static str,
    /// Its keys, each as gpui writes a keystroke. Two that are pressed one after the other have a space between them:
    /// `g i`.
    pub keys: &'static [&'static str],
    reach: Reach,
    when_held: WhenHeld,
    listed: Listed,
    pub command: C,
    /// Whether it can be done now. The palette offers it only then.
    pub when: fn(&S) -> bool,
}

impl<C, S> Named<C, S> {
    /// A command without a key and without an icon.
    pub const fn new(
        name: &'static str,
        group: Group,
        kind: Kind,
        command: C,
        when: fn(&S) -> bool,
    ) -> Self {
        Self {
            name,
            group,
            kind,
            symbol: None,
            caps: "",
            keys: &[],
            reach: Reach::Window,
            when_held: WhenHeld::Nothing,
            listed: Listed::WithALine,
            command,
            when,
        }
    }

    /// The same with `symbol` as its icon.
    pub const fn with_symbol(mut self, symbol: Symbol) -> Self {
        self.symbol = Some(symbol);
        self
    }

    /// The same with `keys`, which read as `caps`.
    pub const fn with_keys(mut self, caps: &'static str, keys: &'static [&'static str]) -> Self {
        self.caps = caps;
        self.keys = keys;
        self
    }

    /// The same, with its keys also working in a text field.
    pub const fn in_fields_too(mut self) -> Self {
        self.reach = Reach::Fields;
        self
    }

    /// The same, going on for as long as I hold its key: a command that goes one further each time.
    pub const fn repeating(mut self) -> Self {
        self.when_held = WhenHeld::Repeats;
        self
    }

    /// The same, whose keys are in the list of every key by a line that stands for several commands.
    pub const fn sharing_a_line(mut self) -> Self {
        self.listed = Listed::WithOthers;
        self
    }

    /// Whether `key` is one of its keys, and works while the keys are at `focus`.
    pub fn has(&self, key: &str, focus: Focus) -> bool {
        self.works_at(key, focus) && self.keys.contains(&key)
    }

    fn works_at(&self, key: &str, focus: Focus) -> bool {
        match focus {
            Focus::Commands | Focus::Tab => true,
            // The others are the session's.
            Focus::Session => key.contains("cmd-"),
            Focus::Text | Focus::TextInPlace => self.reach == Reach::Fields,
            Focus::Menu => false,
        }
    }
}

/// The command that `key` runs in `commands` while the keys are at `focus`.
pub fn command_for<C: Clone, S>(commands: &[Named<C, S>], key: &str, focus: Focus) -> Option<C> {
    commands
        .iter()
        .find(|named| named.has(key, focus))
        .map(|named| named.command.clone())
}

/// Whether `command` is one of `commands` that goes on while I hold its key.
pub fn repeats<C: PartialEq, S>(commands: &[Named<C, S>], command: &C) -> bool {
    commands
        .iter()
        .any(|named| named.when_held == WhenHeld::Repeats && named.command == *command)
}

/// Whether `key` is the first of two that run one of `commands` when they are pressed one after the other.
pub fn is_a_first_key<C, S>(commands: &[Named<C, S>], key: &str, focus: Focus) -> bool {
    commands
        .iter()
        .filter(|named| named.works_at(key, focus))
        .flat_map(|named| named.keys)
        .any(|keys| keys.split_once(' ').is_some_and(|(first, _)| first == key))
}

/// What the palette offers of `commands`: those that can be done now, as `state` has it.
pub fn offered<C: Clone, S>(commands: &[Named<C, S>], state: &S) -> Vec<Offer<C>> {
    commands
        .iter()
        .filter(|named| (named.when)(state))
        .map(|named| Offer {
            id: format!("command:{}", named.name),
            under: "Commands",
            kind: Some(named.kind),
            symbol: named.symbol,
            title: named.name.to_owned(),
            beside: String::new(),
            right: named.caps.to_owned(),
            mark: None::<Mark>,
            words: named.group.title().to_owned(),
            command: named.command.clone(),
            then: Then::Closes,
        })
        .collect()
}

/// A command that has a key, as the list of every key shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyLine {
    pub group: Group,
    pub name: &'static str,
    pub caps: &'static str,
}

/// Those of `commands` that have a key, and a line of their own for it.
pub fn key_lines<C, S>(commands: &[Named<C, S>]) -> impl Iterator<Item = KeyLine> {
    commands
        .iter()
        .filter(|named| !named.keys.is_empty() && named.listed == Listed::WithALine)
        .map(|named| KeyLine {
            group: named.group,
            name: named.name,
            caps: named.caps,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The commands of a feature whose state is how many things it has.
    const COMMANDS: [Named<&str, usize>; 3] = [
        Named::new("Next", Group::GoTo, Kind::Moves, "next", |things| {
            *things > 0
        })
        .with_keys("J ↓", &["j", "down"])
        .repeating(),
        Named::new("Filter", Group::GoTo, Kind::Often, "filter", |_| true)
            .with_keys("G I", &["g i"]),
        Named::new("Refresh", Group::Window, Kind::Acts, "refresh", |_| true)
            .with_keys("⌘R", &["cmd-r"])
            .in_fields_too(),
    ];

    #[test]
    fn a_key_runs_its_command_in_the_window_and_in_a_field_when_it_says_so() {
        assert_eq!(command_for(&COMMANDS, "j", Focus::Commands), Some("next"));
        assert_eq!(
            command_for(&COMMANDS, "down", Focus::Commands),
            Some("next")
        );
        assert_eq!(command_for(&COMMANDS, "j", Focus::Text), None);
        assert_eq!(
            command_for(&COMMANDS, "cmd-r", Focus::Text),
            Some("refresh")
        );
        assert_eq!(command_for(&COMMANDS, "cmd-r", Focus::Menu), None);
        assert_eq!(command_for(&COMMANDS, "q", Focus::Commands), None);
    }

    #[test]
    fn a_session_leaves_the_keys_with_command_to_the_app_and_has_every_other_one() {
        assert_eq!(
            command_for(&COMMANDS, "cmd-r", Focus::Session),
            Some("refresh")
        );
        assert_eq!(command_for(&COMMANDS, "j", Focus::Session), None);
        assert!(!is_a_first_key(&COMMANDS, "g", Focus::Session));
        assert_eq!(command_for(&COMMANDS, "j", Focus::Tab), Some("next"));
    }

    #[test]
    fn only_a_command_that_says_so_goes_on_while_its_key_is_held() {
        assert!(repeats(&COMMANDS, &"next"));
        assert!(!repeats(&COMMANDS, &"filter"));
        assert!(!repeats(&COMMANDS, &"no command"));
    }

    #[test]
    fn only_the_first_of_two_keys_waits_for_the_other() {
        assert!(is_a_first_key(&COMMANDS, "g", Focus::Commands));
        assert!(!is_a_first_key(&COMMANDS, "i", Focus::Commands));
        assert!(!is_a_first_key(&COMMANDS, "g", Focus::Text));
        assert_eq!(
            command_for(&COMMANDS, "g i", Focus::Commands),
            Some("filter")
        );
    }

    #[test]
    fn what_cannot_be_done_now_is_not_offered_and_keeps_its_place_among_the_keys() {
        let titles = |things: usize| -> Vec<String> {
            let offers = offered(&COMMANDS, &things);
            offers.into_iter().map(|offer| offer.title).collect()
        };
        assert_eq!(titles(1), ["Next", "Filter", "Refresh"]);
        assert_eq!(titles(0), ["Filter", "Refresh"]);
        assert_eq!(key_lines(&COMMANDS).count(), 3);
    }
}
