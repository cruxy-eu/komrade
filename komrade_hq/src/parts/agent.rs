//! The agent of a session with its sign, as its tab has it.

use std::time::Duration;

use gpui::{Div, Hsla, div, prelude::*, px};
use komrade_hq_inbox::{AgentView, Sign, words};
use komrade_hq_theme::bits::turning;
use komrade_hq_theme::{Icon, Theme};
use komrade_sessions_client::AgentCli;

/// How long the ring around an agent that works takes to turn around.
const TURN: Duration = Duration::from_millis(1300);

/// What runs in a session, with a mark for what needs me: its `agent`, or a plain shell when it has none. `behind` is
/// the colour that it stands on.
pub(super) fn agent_icon(agent: Option<AgentView>, behind: Hsla, theme: &Theme) -> Div {
    let icon = match agent.and_then(|it| it.cli) {
        Some(AgentCli::Claude) => Icon::Claude,
        Some(AgentCli::Unknown) | None => Icon::Session,
    };
    let sign = agent.and_then(|it| it.sign);
    let (colour, size) = match sign {
        Some(Sign::Works) => (theme.text, 11.),
        Some(Sign::Waits | Sign::Blocked | Sign::Failed) => (theme.text, 14.),
        Some(Sign::Done) | None => (theme.muted, 14.),
    };
    // `past` is how far its edge is past the corner of the icon.
    let dot = |size: f32, past: f32, colour: Hsla| {
        let dot = div().absolute().top(px(-past)).right(px(-past));
        dot.size(px(size)).rounded_full().bg(colour)
    };
    let marks = match sign {
        // A border is drawn over what is in it, so the part that turns lies next to the ring and not in it.
        Some(Sign::Works) => {
            let ring = || {
                let ring = div().absolute().top(px(-1.)).left(px(-1.));
                ring.size(px(20.))
            };
            let turns = turning(Icon::Turn.in_colour(theme.text).size(px(20.)), TURN);
            let still = ring().rounded_full().border(px(1.5));
            vec![still.border_color(theme.ring), ring().child(turns)]
        }
        // What is behind the icon goes around the dot, so the icon does not touch it.
        Some(Sign::Waits) => vec![dot(11., 3., behind), dot(7., 1., theme.accent)],
        Some(Sign::Blocked | Sign::Failed) => vec![dot(7., 1., theme.red)],
        Some(Sign::Done) | None => Vec::new(),
    };
    div()
        .relative()
        .size(px(18.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .child(icon.in_colour(colour).size(px(size)))
        .children(marks)
}

/// What an agent is called, and what its session asks of me: `Claude, waits for you`, or `Claude` alone for one that is
/// idle.
pub(super) fn says(agent: AgentView) -> String {
    let name = match agent.cli {
        Some(AgentCli::Claude) => "Claude",
        Some(AgentCli::Unknown) => "An agent",
        None => "A session",
    };
    match agent.sign {
        Some(sign) => format!("{name}, {}", words::sign(sign)),
        None => name.to_owned(),
    }
}
