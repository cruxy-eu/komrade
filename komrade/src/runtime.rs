//! What a command runs on, put together. tmux is named here, and by no command: another terminal runtime would take its
//! place in this file.

use std::sync::Arc;

use komrade_agents::environment::OF_AN_AGENT;
use komrade_session::Seat;
use komrade_tmux::{TmuxContext, TmuxEnvironment, TmuxPtyBackend, TmuxSeat};

/// The variables of my shell that say where my terminals are, which a service takes along to find the same ones.
pub const WHERE_TERMINALS_ARE: [&str; 1] = ["TMUX_TMPDIR"];

/// The seat of whoever runs this command.
pub fn seat() -> impl Seat + 'static {
    TmuxSeat::new(terminals(), TmuxEnvironment::of_this_process())
}

/// The terminals on my default tmux server.
fn terminals() -> TmuxPtyBackend<TmuxContext> {
    TmuxPtyBackend::new(Arc::new(TmuxContext::new(&OF_AN_AGENT)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tmux_server_that_a_command_starts_gets_nothing_of_an_agent() {
        assert_eq!(terminals().dropped(), OF_AN_AGENT);
    }
}
