//! What the "+" after the tabs offers of the open workspace: its sessions without a tab, a new one, and Changes.

use crate::palette::{Offer, Symbol, Then};
use crate::shell::ShellCommand;
use crate::tabs::{NewSession, Tab, TabCommand, TabsView};

/// The captions of the lines, in their order. The feature that adds a repository has its lines under the last one.
const WITHOUT_A_TAB: &str = "Runs without a tab";
const NEW_SESSION: &str = "New session";
const OPEN: &str = "Open";
pub const THIS_WORKSPACE: &str = "This workspace";

pub(crate) fn offers(tabs: &TabsView<'_>) -> Vec<Offer<ShellCommand>> {
    if !tabs.is_of_a_workspace() {
        return Vec::new();
    }
    let line = |id: String, under, symbol, title: &str, command| Offer {
        id,
        under,
        kind: None,
        symbol: Some(symbol),
        title: title.to_owned(),
        beside: String::new(),
        right: String::new(),
        mark: None,
        words: String::new(),
        command: ShellCommand::Tabs(command),
        then: Then::Closes,
    };
    let sessions = tabs.without_a_tab.iter().map(|session| {
        line(
            format!("session:{}", session.id),
            WITHOUT_A_TAB,
            Symbol::Session,
            &session.name,
            TabCommand::GoTo(Tab::Session(session.id.clone())),
        )
    });
    let new = [
        ("claude", Symbol::Claude, "Claude", NewSession::Claude),
        ("shell", Symbol::Session, "Plain shell", NewSession::Shell),
    ];
    let new = new.into_iter().filter(|_| tabs.can_start_a_session);
    let new = new.map(|(id, symbol, title, runs)| {
        let id = format!("new-session:{id}");
        line(id, NEW_SESSION, symbol, title, TabCommand::Start(runs))
    });
    let changes = tabs.has_changes().then(|| {
        line(
            "changes".to_owned(),
            OPEN,
            Symbol::File,
            "Changes",
            TabCommand::GoTo(Tab::Changes),
        )
    });
    sessions.chain(new).chain(changes).collect()
}
