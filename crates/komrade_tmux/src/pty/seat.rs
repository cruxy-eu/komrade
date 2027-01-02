//! The seat that I sit at, as tmux has it: a client of the server, which shows one session at a time.

use komrade_pty::{ConnectError, PtyBackend as _, PtyName};
use komrade_session::{
    Question, QuestionAnswer, Seat, SeatError, SeatName, Show, Sits, TerminalName,
};

use crate::{Context, TmuxError};

use super::{TmuxPty, TmuxPtyBackend};

/// What tmux tells a process that runs in one of its panes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TmuxEnvironment {
    pub sits: Sits,
    /// The pane that it runs in, as `%3`. A process may be told of one and not of the other.
    pub pane: Option<String>,
}

impl TmuxEnvironment {
    /// What this process was told, in `$TMUX` and `$TMUX_PANE`.
    pub fn of_this_process() -> Self {
        Self {
            sits: match std::env::var_os("TMUX") {
                Some(_) => Sits::InTerminal,
                None => Sits::Outside,
            },
            pane: std::env::var("TMUX_PANE").ok(),
        }
    }
}

/// The clients of a tmux server that are terminal windows of the user. One that draws a
/// [`TmuxStream`](super::TmuxStream) is none.
#[derive(Debug)]
pub struct TmuxSeat<C: Context> {
    sessions: TmuxPtyBackend<C>,
    environment: TmuxEnvironment,
}

impl<C: Context + 'static> TmuxSeat<C> {
    pub fn new(sessions: TmuxPtyBackend<C>, environment: TmuxEnvironment) -> Self {
        Self {
            sessions,
            environment,
        }
    }

    fn session(&self, name: &TerminalName) -> Result<TmuxPty<C>, SeatError> {
        let found = self.sessions.connect(&pty_name(name));
        found.map_err(|error| match &*error {
            ConnectError::NotFound => SeatError::NotThere,
            ConnectError::NotListed { reason } | ConnectError::NotInstalled { reason } => {
                SeatError::NotListed {
                    reason: reason.clone(),
                }
            }
        })
    }
}

fn pty_name(name: &TerminalName) -> PtyName {
    PtyName::new(name.as_str())
}

pub(super) fn failed(error: TmuxError) -> SeatError {
    SeatError::Failed {
        reason: error.to_string(),
    }
}

impl<C: Context + 'static> Seat for TmuxSeat<C> {
    fn sits(&self) -> Sits {
        self.environment.sits
    }

    async fn terminal(&self) -> Result<Option<TerminalName>, SeatError> {
        let Some(pane) = &self.environment.pane else {
            return Ok(None);
        };
        let name = self.sessions.session_of_pane(pane).map_err(failed)?;
        Ok(Some(TerminalName::new(name.as_str())))
    }

    async fn name(&self) -> Result<Option<SeatName>, SeatError> {
        let client = self.sessions.current_client().map_err(failed)?;
        Ok(client.map(SeatName::new))
    }

    async fn show(&self, terminal: &TerminalName, how: Show) -> Result<(), SeatError> {
        let session = self.session(terminal)?;
        match how {
            Show::LastUsed => session.switch_to(),
            Show::At { seat } => session.switch_client(seat.as_str()),
            Show::Here => session.attach(),
        }
    }

    async fn move_all(&self, from: &TerminalName, to: &TerminalName) -> Result<(), SeatError> {
        self.session(from)?.send_clients_to(&pty_name(to))
    }

    async fn announce(&self, terminal: &TerminalName, lines: &[String]) -> Result<(), SeatError> {
        self.session(terminal)?.announce(lines)
    }

    async fn ask(
        &self,
        terminal: &TerminalName,
        question: &Question,
    ) -> Result<QuestionAnswer, SeatError> {
        // The frame of a popup takes a line above and one below.
        let height = question.rows.saturating_add(2);
        self.sessions
            .ask_in_popup(
                &pty_name(terminal),
                &question.title,
                &question.program,
                height,
            )
            .map_err(failed)
    }

    async fn say_above(&self, line: Option<&str>) -> Result<(), SeatError> {
        let Some(pane) = &self.environment.pane else {
            return Err(SeatError::Failed {
                reason: "this runs in no terminal of this machine".to_owned(),
            });
        };
        self.sessions.show_above(pane, line).map_err(failed)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::MockContext;
    use crate::client::test_helpers::{CUT, MockBackend};

    const PLAIN: TmuxEnvironment = TmuxEnvironment {
        sits: Sits::Outside,
        pane: None,
    };

    /// `fix`, which tmux calls `$2`, and `komrade-lobby`.
    const LISTED: &str = "$2\tfix\t1\t/git/fix\t/git/fix\t20\t0\tzsh\t1\t1\n\
                          $5\tkomrade-lobby\t0\t/home/me\t\t10\t0\tzsh\t1\t1\n";

    fn in_pane(pane: &str) -> TmuxEnvironment {
        TmuxEnvironment {
            sits: Sits::InTerminal,
            pane: Some(pane.to_owned()),
        }
    }

    fn seat(tmux: MockBackend, environment: TmuxEnvironment) -> TmuxSeat<MockContext> {
        let sessions = TmuxPtyBackend::new(Arc::new(MockContext::new(tmux)));
        TmuxSeat::new(sessions, environment)
    }

    fn asked(seat: &TmuxSeat<MockContext>) -> Vec<Vec<String>> {
        seat.sessions.ctx.backend().all_args()
    }

    fn fix() -> TerminalName {
        TerminalName::new("fix")
    }

    #[tokio::test]
    async fn whoever_runs_in_no_pane_is_in_no_terminal_and_tmux_is_not_asked() {
        let outside = seat(MockBackend::new(), PLAIN);

        assert_eq!(outside.sits(), Sits::Outside);
        assert_eq!(outside.terminal().await, Ok(None));
        assert!(outside.say_above(Some("a line")).await.is_err());
        assert!(asked(&outside).is_empty());
    }

    #[tokio::test]
    async fn whoever_runs_in_a_pane_is_in_its_session_and_says_a_line_above_it() {
        let responses = vec!["fix", "", ""];
        let inside = seat(MockBackend::new().with_responses(responses), in_pane("%3"));

        assert_eq!(inside.sits(), Sits::InTerminal);
        assert_eq!(inside.terminal().await, Ok(Some(fix())));
        inside.say_above(Some("a line")).await.unwrap();

        let asked = asked(&inside);
        assert_eq!(asked.len(), 3);
        for args in asked {
            assert!(args.windows(2).any(|it| it == ["-t", "%3"]), "{args:?}");
        }
    }

    #[tokio::test]
    async fn a_pane_whose_session_tmux_had_no_time_to_name_is_in_no_session_without_a_name() {
        let cut = format!("{CUT}\n");
        let tmux = MockBackend::new().with_responses(vec![&cut]);
        let inside = seat(tmux, in_pane("%3"));

        assert!(inside.terminal().await.is_err());
    }

    #[tokio::test]
    async fn a_terminal_is_shown_at_the_seat_that_is_named_by_the_id_of_its_session() {
        let named = seat(MockBackend::new().with_responses(vec![LISTED, ""]), PLAIN);
        let how = Show::At {
            seat: SeatName::new("/dev/ttys004"),
        };

        named.show(&fix(), how).await.unwrap();

        assert_eq!(
            asked(&named)[1],
            ["switch-client", "-c", "/dev/ttys004", "-t", "$2:"]
        );
    }

    #[tokio::test]
    async fn everybody_who_looks_at_a_terminal_is_moved_to_the_other_one() {
        let clients = "/dev/ttys001\t10\t$2\t5\t 7 \tattached,UTF-8\n";
        let responses = vec![LISTED, clients, ""];
        let any = seat(MockBackend::new().with_responses(responses), PLAIN);
        let lobby = TerminalName::new("komrade-lobby");

        any.move_all(&fix(), &lobby).await.unwrap();

        let to = ["switch-client", "-c", "/dev/ttys001", "-t"];
        assert_eq!(asked(&any)[2][..4], to);
        assert_eq!(asked(&any)[2][4], "=komrade-lobby:");
    }

    #[tokio::test]
    async fn what_is_not_there_is_told_from_what_nobody_can_be_shown() {
        let gone = seat(MockBackend::new().with_responses(vec![LISTED]), PLAIN);
        let nobody = seat(MockBackend::new().with_responses(vec![LISTED]), PLAIN);
        let notes = TerminalName::new("notes");

        let not_there = gone.show(&notes, Show::LastUsed).await;
        let nobody_there = nobody.show(&fix(), Show::LastUsed).await;

        assert_eq!(not_there, Err(SeatError::NotThere));
        assert_eq!(nobody_there, Err(SeatError::NobodyThere));
        // What I read of each, which goes into the messages of the daemon as it is.
        assert_eq!(SeatError::NotThere.to_string(), "session not found");
        assert_eq!(
            SeatError::NobodyThere.to_string(),
            "no terminal client is there to show it in"
        );
    }

    #[tokio::test]
    async fn a_question_has_the_room_it_asks_for_inside_the_frame() {
        let clients = "/dev/ttys004\t40\t$2\t20\t 7 \tattached,UTF-8\n";
        let tmux = MockBackend::new().with_responses(vec![clients, ""]);
        let asks = seat(tmux.with_popup_exit(QuestionAnswer::YES), PLAIN);
        let question = Question {
            title: " KOMRADE ".to_owned(),
            program: "ask".to_owned(),
            rows: 10,
        };

        let answer = asks.ask(&fix(), &question).await;

        assert_eq!(answer, Ok(QuestionAnswer::Yes));
        let popup = &asked(&asks)[1];
        for size in [["-w", "76"], ["-h", "12"]] {
            assert!(popup.windows(2).any(|it| it == size), "{popup:?}");
        }
    }
}
